# emu8086 v4.08 Internals & Technical Blueprint

Source installation analyzed:
`$WINEPREFIX/drive_c/emu8086/`

---

## 1. Environment & Binary Layout Overview

- **Version:** `emu8086 v4.08` (Visual Basic 6 executable `emu8086.exe`, 2,244,608 bytes; bundled helper DLLs `diasm.dll`, `MicroAsm.dll`; bundled `fasm/FASM.EXE` Flat Assembler v1.64, 75,264 bytes).
- **ROM / Vector / Floppy Images:**
  - `INT_VECT` (1,045 bytes = `0x415`): loaded at physical `00000h..00414h` (1 KB IVT + 21-byte initial BDA tail).
  - `BIOS_ROM` (49,147 bytes = `0xBFFB`): loaded at physical `0F4000h`. Interrupt stubs use `FF FF CD <int_num> CF` (`BIOS DI` hypercall trap + `IRET`).
  - `FLOPPY_0` (1,474,560 bytes): raw 1.44 MB floppy image for BIOS `INT 13h` / boot emulation (`FLOPPY_0`..`FLOPPY_3`).
  - `vdrive/A..F` & `vdrive/tmp`: host directory tree mapping DOS drives `A:`..`F:` for `INT 21h` file operations (unqualified paths default to `C:\emu8086\MyBuild\`).
- **Configuration (`emu8086.ini`):**
  - `MASM_PATH=C:\MASM611\` (optional external MASM invoked by `#masm#`)
  - `EMUPORT=c:\emu8086.io` (64 KB shared file-backed I/O space)
  - `HW_INTERRUPT_FILE=c:\emu8086.hw`, `HARDWARE_INTERRUPTS=true`
  - `START_OUTSIDE_DEVICES_FOLDER=false` (restricts `#start=...#` to `c:\emu8086\devices\` unless `true`)
  - `STRICT_SYNTAX=true` (enforces operand size matching, e.g. 16-bit reg vs 8-bit EA)
  - `ENABLE_STEP_BACK=true` (step-back undo history, including `OUT` undo)
  - `SILENT_ASSEMBLER=false` (controls status window during `/a` batch assembly)
  - `TRIM_ORIGINAL_SOURCE=true`, `LISTING=true`, `ALWAYS_BACKUP=true`, `SCREEN_HOTKEYS=true`

---

## 2. Documentation Synthesis (`documentation/*.html`)

### 2.1 `compiler.html`
- **Output format directives:**
  - `#make_com#`: raw binary loaded at `CS:0100h` (requires `ORG 100h`; auto-detected if `ORG 100h` is present). Entry point is always first byte (`0100h`).
  - `#make_exe#`: DOS MZ executable with header, multi-segment, stack segment required (auto-detected if stack segment is defined). Entry point defined by `END <label>`.
  - `#make_bin#`: raw binary loaded at custom segment/offset defined in sidecar `<name>.binf`. If `.binf` is missing, falls back to `default.binf` (`0100:0000`, `SP=FFFEh`, `MEM=0100:FFFE,00FF-0100:FF00,F4`). Note: `ORG` must match `LOAD_OFFSET` if non-zero.
  - `#make_boot#`: identical binary output to `.bin` (`.boot` extension is obsolete), pre-configured `.binf` to load at `0000:7C00h` (`CS=0000`, `IP=7C00`), requires `ORG 7C00h`, size < 512 bytes.
- **`.BINF` preset directives (all hex, no suffix needed in `#...#`):**
  - `#LOAD_SEGMENT=xxxx#`, `#LOAD_OFFSET=xxxx#` (default `0100` / `0000`; if omitted, `CS`/`IP` are used and vice versa)
  - `#CS=xxxx#`, `#IP=xxxx#`, `#DS=xxxx#`, `#ES=xxxx#`, `#SS=xxxx#`, `#SP=xxxx#`
  - `#AX=xxxx#` (or `#AL=xx#`, `#AH=xx#`), `#BX=xxxx#` (`#BL#`/`#BH#`), `#CX=xxxx#` (`#CL#`/`#CH#`), `#DX=xxxx#` (`#DL#`/`#DH#`), `#SI=xxxx#`, `#DI=xxxx#`, `#BP=xxxx#`
  - `#MEM=nnnn,[bytestring]-nnnn:nnnn,[bytestring]#`: pre-populates virtual RAM in hex (2 chars per byte, spaces ignored, `-` separates entries; physical or `seg:off`).
- **`.BINF` file format:** Fixed line order (line 1 = load segment, line 2 = load offset, lines 3..10 = `AL, AH, BL, BH, CL, CH, DL, DH`, lines 11..19 = `DS, ES, SI, DI, BP, CS, IP, SS, SP`, optional `MEM=...` line). Comments after `;` are ignored; line numbers are strictly positional.
- **Compiler sidecar artifacts:** `*.~asm` (source snapshot), `*.debug` (source-to-IP map), `*.symbol` (symbol table for Variables window), `*.list` (machine code listing when `LISTING=true`), `*.binf` (for `.bin`/`.boot`).
- **8086 compatibility lowering:** Multi-bit shifts/rotates like `ROL AL, 5` are assembled into 5 sequential `ROL AL, 1` instructions for original 8086 compatibility.

### 2.2 `compatibility.html`
- Syntax is largely MASM/TASM compatible, but **unique `#...#` directives** (`#make_bin#`, `#make_boot#`, `#cs=...#`, `#fasm#`, `#masm#`, `#start=...#`) must be commented out for MASM/TASM.
- `ASSUME` is **ignored**; manual segment overrides (`CS:`, `DS:`, `ES:`, `SS:`) are required when accessing segments other than `DS` (or `SS` for `BP`).
- Segmentless `.com` files do not need `SEGMENT`/`ENDS`/`END start`, though if `END <label>` is used on a `.com`, `<label>` must resolve to `100h` or an error is raised.
- Short size overrides **`b.`** (`byte ptr`) and **`w.`** (`word ptr`) are emu8086-specific extensions (must be expanded for MASM/TASM).
- `LABEL` directive is poorly supported across assemblers; use `name:` + `MOV DX, name` or `OFFSET`.
- `SEG var` returns `CS` when no explicit segments are defined (`mov dx, seg var1` -> `mov dx, cs`).
- `emu8086` always zero-initializes uninitialized variables (`db ?` / `dw ?`) in the binary, unlike MASM/FASM trailing `?` behavior (noted in `fasm_compatibility.asm`).

### 2.3 `io.html`
- Ports `0000h..0FFFFh` (0..65535) map directly to byte offsets `0..65535` in `c:\emu8086.io`.
- Hardware interrupts: while `IF=1` (`STI`), emulator polls first 256 bytes of `c:\emu8086.hw`; any non-zero byte at offset `N` triggers `INT N` via IVT (`0000:0000..03FF`) and resets byte `N` back to `00h`.
- Summarizes Traffic Lights (port 4, word), Stepper Motor (port 7, byte), and Robot (ports 9, 10, 11).

### 2.4 `memory.html` (Empirically Verified Against `INT_VECT` and `BIOS_ROM`)
- **Physical memory map:**
  - `00000..003FFh`: IVT (`INT_VECT` bytes `0..1023`).
  - `00400..004FFh`: BIOS Data Area / System Info Area (`INT_VECT` bytes `1024..1044` initialize `00400..00414h`, then updated dynamically).
  - `00500..9FFFFh`: Free conventional RAM (654,080 bytes).
  - `A0000..B0FFFh`: VGA graphics memory (`INT 10h` mode `13h`, 320x200x256 = 64,000 bytes).
  - `B1000..B7FFFh`: Reserved (unused).
  - `B8000..BFFFFh`: 32 KB CGA text video memory, 8 pages of `1000h` (4,096 bytes) each.
  - `C0000..F3FFFh`: Reserved.
  - `F4000..10FFEFh`: `BIOS_ROM` loaded at `F4000h`.
- **Verified `INT_VECT` entries:**
  - `INT 00h` -> `F400:0170` (divide error)
  - `INT 04h` -> `F400:0180` (`INTO` overflow)
  - `INT 10h` -> `F400:0190` (video)
  - `INT 11h` -> `F400:01D0` (equipment list)
  - `INT 12h` -> `F400:01A0` (memory size)
  - `INT 13h` -> `F400:01B0` (disk)
  - `INT 15h` -> `F400:01E0` (BIOS wait)
  - `INT 16h` -> `F400:01C0` (keyboard)
  - `INT 17h` -> `F400:0400` (printer)
  - `INT 19h` -> `FFFF:0000` (reboot)
  - `INT 1Ah` -> `F400:0160` (time)
  - `INT 1Eh` -> `F400:AFC7` (diskette parameter table)
  - `INT 20h` -> `F400:0150` (DOS terminate)
  - `INT 21h` -> `F400:0200` (DOS services)
  - `INT 33h` -> `F400:0300` (mouse)
  - All other vectors -> `F400:0100` (`FF FF CD FF CF`, decoded as `BIOS DI` `INT 0FFh` default error stub).
- **BDA (`0040h:...`) fields:**
  - `0040:0010` (WORD): Equipment list (`0x0023` in `INT_VECT` initial image; bits 7-6 = floppy count - 1, bits 5-4 = `10` 80x25 CGA, bit 2 = PS/2 mouse, bit 1 = math coproc, bit 0 = booted from floppy).
  - `0040:0013` (WORD): `0280h` (640 KB).
  - `0040:004A` (WORD): Screen columns (doc notes default `0032h` = 50 cols, updated when mode/size changes; standard mode 3 = 80).
  - `0040:004E` (WORD): Active video page offset past `B800:0000`.
  - `0040:0050` (8 WORDs): Row/col cursor positions for pages 0..7.
  - `0040:0062` (BYTE): Active video page (0..7).
  - `0040:0084` (BYTE): Rows on screen minus one (doc notes `13h` = 20 rows default for resized emulator window; 24 for standard 25-row mode).

### 2.5 `debug.html`, `custom_memory_map.html`, `stop_on_condition.html`
- **`debug.html` (Emulator Extended Debug CLI):**
  - `c <addr1> [L <len>] <addr2>`: compare arrays (default `L=8`), prints only differing bytes. Supports registers/variables as params.
  - `i <port>` / `iw <port>`: read & print byte / word from I/O port.
  - `o <port> <val>` / `ow <port> <val>`: write byte / word to I/O port.
  - `d [seg:][addr] [L <len>]`: dump 128 bytes (or `L` bytes); default segment `CS`; supports `[bx+si]`, spaces around `L` required (use `[L]` if variable is named `L`).
  - `t` (single step), `p` (step over proc/int), `r` (show regs + instruction), `rf` (view/set flags), `r <reg>` (view/set register). All input/output is hex without `h` suffix required.
- **`custom_memory_map.html`:**
  - Create `c:\emu8086\custom_memory_map.inf` with lines `<hex_addr> - <filename>` (physical or `seg:off`).
  - Optional `NO_SYS_INFO` line stops emulator from overwriting `00400h..00500h`.
  - Disables standard interrupts unless custom IVT + handlers are loaded.
- **`stop_on_condition.html`:**
  - Accessible via `Debug -> Stop on condition`; active **only while its window is open**.
  - Numeric literals: decimal (`5`), binary (`101b`), hex (`34h`, `h` suffix required for expression constants, though memory seg/off fields take bare hex).
  - Operators: `~` (bitwise NOT), `*`, `/`, `%`, `+`, `-` (binary/unary), `<<`, `>>`, `&`, `^`, `|`.

### 2.6 `8086_bios_and_dos_interrupts.html` (+ `version.txt` additions)
Supported interrupts documented (plus `INT 21h/43h` added in v4.02 per `version.txt`):
- **`INT 10h` (Video BIOS):**
  - `AH=00h`: Set video mode (`AL=00h` 40x25 text 16-color 8 pages; `03h` 80x25 text 16-color 8 pages; `13h` 320x200 256-color graphics 1 page).
  - `AH=01h`: Set cursor shape (`CH` start + bit 5 hide, `CL` bottom).
  - `AH=02h`: Set cursor pos (`DH`=row, `DL`=col, `BH`=page).
  - `AH=03h`: Get cursor pos/size (`BH`=page -> `DH,DL,CH,CL`).
  - `AH=05h`: Select active page (`AL`=0..7).
  - `AH=06h` / `07h`: Scroll window up/down (`AL`=lines, `0`=clear; `BH`=attr; `CH,CL`..`DH,DL`).
  - `AH=08h`: Read char & attr at cursor (`BH`=page -> `AH`=attr, `AL`=char).
  - `AH=09h` / `0Ah`: Write char+attr / char-only (`AL`=char, `BH`=page, `BL`=attr, `CX`=count).
  - `AH=0Ch` / `0Dh`: Set/Get pixel in mode `13h` (`CX`=col, `DX`=row, `AL`=color).
  - `AH=0Eh`: Teletype output (`AL`=char, current active page).
  - `AH=13h`: Write string (`AL`=mode bits 0..1, `BH`=page, `BL`=attr, `CX`=len, `DL,DH`=col,row, `ES:BP`=ptr).
  - `AX=1003h`: Toggle intensity/blinking (`BL=0` intensity, `BL=1` blink not supported, `BH=0`).
- **`INT 11h`:** Get BIOS equipment list -> `AX` (`0040:0010h`).
- **`INT 12h`:** Get conventional memory KB -> `AX` (`0040:0013h`, `640`).
- **`INT 13h`:** Floppy disk (`AH=00h` reset, `02h` read sectors, `03h` write sectors on `FLOPPY_0..3`; `AL`=count, `CH`=cyl 0..79, `CL`=sector 1..18, `DH`=head 0..1, `DL`=drive 0..3, `ES:BX`=buf; returns `CF`, `AH`=status, `AL`=transferred).
- **`INT 15h / AH=86h`:** Microsecond wait (`CX:DX` us, ~977 us resolution; returns `CF`).
- **`INT 16h`:** Keyboard (`AH=00h` blocking read no echo -> `AH`=scancode, `AL`=ASCII; `AH=01h` non-blocking peek -> `ZF=1` empty, `ZF=0` available).
- **`INT 19h`:** System reboot (halts emulator).
- **`INT 1Ah / AH=00h`:** Get system time (`CX:DX` ticks since midnight at ~18.20648 Hz; note: `AL` midnight flag is **not** set by emulator).
- **`INT 20h`:** Terminate program.
- **`INT 21h` (Emulated MS-DOS, paths mapped under `c:\emu8086\vdrive\<drive>\`, 8.3 filenames):**
  - Console/Printer: `01h` read w/ echo, `02h` write char (`DL`), `05h` printer char (`DL`), `06h` direct console (`DL=0..254` out, `255` in), `07h` read no echo, `09h` write `$`-string (`DS:DX`), `0Ah` buffered line input (`DS:DX`: byte0=max, byte1=actual), `0Bh` check stdin (`AL=00/FF`), `0Ch` flush & run input `AL` (`01,06,07,08,0Ah`).
  - Drives/Dirs: `0Eh` set default drive (`DL`), `19h` get default drive (`AL`), `39h` mkdir, `3Ah` rmdir, `3Bh` chdir, `47h` getcwd (`DL`, `DS:SI` 64B).
  - IVT/Time: `25h` set vector (`AL`, `DS:DX`), `35h` get vector (`AL` -> `ES:BX`), `2Ah` get date (`CX`=yr, `DH`=mo, `DL`=day, `AL`=dow), `2Ch` get time (`CH`=hr, `CL`=min, `DH`=sec, `DL`=1/100s).
  - Files: `3Ch` create/truncate (`CX`=attr, `DS:DX`), `3Dh` open (`AL`=0/1/2), `3Eh` close (`BX`), `3Fh` read (`BX,CX,DS:DX`; v4.06 fixed `AX=0` on EOF), `40h` write (`BX,CX,DS:DX`; `CX=0` truncates/extends), `41h` delete, `42h` lseek (`AL`=0/1/2, `BX`, `CX:DX` -> `DX:AX`), `43h` get/set file attributes (v4.02, `AL=0/1`, `CX`=attrs, `DS:DX`), `56h` rename/move (`DS:DX` -> `ES:DI`).
  - Exit: `4Ch` terminate (`AL`=exit code).
- **`INT 33h` (Mouse):** `AX=0000h` init (`AX=FFFFh, BX=buttons`), `0001h` show, `0002h` hide, `0003h` get state (`BX`=1/2/3 buttons, `CX`=X, `DX`=Y; in `320x200` mode `CX` is doubled).

- **Interrupts & DOS additions (`version.txt`):** `INT 21h/43h` (get/set file attributes), `INT 21h/48h` (allocate memory), `INT 21h/4Eh` & `4Fh` (findfirst/findnext), `INT 21h/57h AL=0/1` (get/set file timestamp).
- **Syntax & FASM additions (`version.txt` + `fasm_compatibility.asm`):**
  - `.RADIX <base>` supported (2, 8, 10, 16), though explicit suffixes (`h/o/b/d`) override `.RADIX`.
  - `DD` double-word variables, `JMP FAR <dd_var>`, `JMP $3` (MASM-compatible relative to location counter) and `JMP $3+2` (skip 3 bytes past 2-byte JMP).
  - `b-a` offset difference without `OFFSET` keyword; `MOV AH, v+1` (though `MOV AH, [v+1]` preferred); multi-line `COMMENT * ... *`.
  - FASM (`#fasm#` or `format mz` or comment starting with `fasm example`): case-sensitive symbols; `mov ax, a` loads **offset** while `mov ax, [a]` loads **value** (opposite of integrated assembler); no `OFFSET`, `PROC`/`ENDP`, `COMMENT *`, or `byte ptr`/`word ptr` (uses `byte`/`word`); 8087 FPU Beta instructions (`FCOMP st1`, `FCOM st1`, `FXCHG st1`).

### 2.7 `8086_instruction_set.html` Structure & Key Quirks
- Covers full 8086 instruction set alphabetically (`AAA` through `STOSW`) with operand forms, algorithms, examples, and flag matrix (`C Z S O P A`).
- **Key emulator/assembler quirks noted:**
  1. **80186 extensions included:** `PUSHA`, `POPA`, and `PUSH immediate` are explicitly documented and supported (with `Note: works only on 80186 CPU and later!`).
  2. **Multi-bit shifts/rotates unrolling:** `RCL/RCR/ROL/ROR/SAL/SAR/SHL/SHR op, imm` with `imm > 1` are assembled into `imm` sequential 1-bit shift/rotate opcodes (`xx, 1`).
  3. **`LEA` optimization:** `LEA reg, var` is automatically assembled as `MOV reg, offset var` when no index registers are present.
  4. **Short conditional jump auto-workaround (v4.02+):** Out-of-range conditional jumps (`<-128` or `>+127`) are automatically rewritten as opposite short jump over a 3-byte near `JMP` (5 bytes total).
  5. **Alias normalization in disassembler:** `JE`/`JZ`, `JC`/`JB`/`JNAE`, `JNC`/`JNB`/`JAE`, etc. share identical opcodes and disassemble to the canonical mnemonic (`JZ`, `JB`, `JNB`).

### 2.8 `asm_tutorial_01.html` through `asm_tutorial_12.html`
- **01:** Computer model, 8 GP registers (`AX..SP`), segment registers (`CS,DS,ES,SS`), physical address `seg*10h + off`, `IP`, flags.
- **02:** 8086 addressing modes (`[BX/BP + SI/DI + d8/d16]`, default `DS` except `BP`->`SS`), `BYTE PTR`/`WORD PTR` (`b.`/`w.`), `MOV` legal operands, direct VGA text write to `B800h`.
- **03:** Variables (`DB`, `DW`, `?`, unnamed variables), `ORG 100h`, arrays & `DUP`, `LEA` vs `OFFSET`, `EQU` constants, Variables window array inspection.
- **04:** Software vs hardware interrupts, `INT`/`AH` sub-function convention, `INT 10h/0Eh` example.
- **05:** `INCLUDE 'emu8086.inc'` search order (source dir first, then `inc\`), macro expansion vs `DEFINE_*` procedures placed before `END`.
- **06:** Flags (`CF,ZF,SF,OF,PF,AF,IF,DF`) and 3 arithmetic/logic groups (`ADD..XOR`, `MUL..IDIV`, `INC..NEG` noting `NOT` affects no flags).
- **07:** Flow control (`JMP`, single-flag/signed/unsigned conditional jumps, `LOOP`/`LOOPE`/`LOOPNE`/`JCXZ`), `+/-127` byte jump workaround, `$` relative immediate jumps (`jmp $3+2`, `jne $-5`).
- **08:** Procedures (`PROC`/`ENDP`, `CALL`/`RET`), register parameter passing, `b.`/`w.` memory comparison.
- **09:** The Stack (`SS:SP`, `PUSH`/`POP` 16-bit LIFO, COM default `SP=FFFEh` pointing to `0000h` return address, Stack viewer).
- **10:** Macros (`MACRO`/`ENDM`, must be defined before use, `LOCAL` directive to prevent duplicate label errors).
- **11:** Explicitly marked *"This tutorial is unpublished."*
- **12:** Controlling external virtual devices (`Traffic_Lights.exe`, `Stepper_motor.exe`, `LED_Display.exe`, `Thermometer.exe`, `Printer.exe`, `Robot.exe`, `Simple.exe`) via `#start=...#` and `IN`/`OUT`.

---

## 3. `inc/emu8086.inc` & Start-up Templates

### 3.1 `inc/emu8086.inc` Complete Specification

#### Inline Macros
| Macro | Params | Action | Clobbers |
|---|---|---|---|
| `PUTC` | `char` | Prints single char via `INT 10h / AH=0Eh` (`MOV AL, char`). | Flags only (pushes/pops `AX`) |
| `PRINT` | `sdat` | Embeds `DB sdat, 0` inline (`JMP` over it), prints using `CS:[SI]` via `INT 10h / AH=0Eh`. | Flags only (pushes/pops `AX, SI`) |
| `PRINTN` | `sdat` | Same as `PRINT` but appends `13, 10, 0`. | Flags only (pushes/pops `AX, SI`) |
| `CURSOROFF` | none | Hides text cursor (`INT 10h / AH=01h, CH=28h, CL=09h`). | Flags only (pushes/pops `AX, CX`) |
| `CURSORON` | none | Shows text cursor (`INT 10h / AH=01h, CH=08h, CL=09h`). | Flags only (pushes/pops `AX, CX`) |
| `GOTOXY` | `col, row` | Sets cursor on page 0 (`INT 10h / AH=02h, BH=0, DH=row, DL=col`). | Flags only (pushes/pops `AX, BX, DX`) |

#### `DEFINE_*` Near Procedures (must be declared once, after `ORG 100h` or inside code segment, before `END`)
| Macro -> Proc | Inputs | Outputs | Preserves / **Clobbers** | Implementation Notes & Quirks |
|---|---|---|---|---|
| `DEFINE_SCAN_NUM` -> `SCAN_NUM` | Keyboard (`INT 16h/00h`) | `CX` = signed 16-bit integer | Preserves `AX, DX, SI`; **sets `CX`**, clobbers flags | Echoes via `INT 10h/0Eh`. Supports Backspace (div by `CS:ten`), `-` sets `CS:make_minus=1`, overflow checks `DX!=0` or `CF=1` and reverses. Self-modifying/CS-data (`make_minus DB ?`, `ten DW 10`). |
| `DEFINE_PRINT_STRING` -> `PRINT_STRING` | `DS:SI` -> NUL-terminated string | Screen output | Preserves all GP regs (`AX, SI`); clobbers flags | Reads `DS:[SI]`, prints via `INT 10h/0Eh`. |
| `DEFINE_PTHIS` -> `PTHIS` | Inline NUL-terminated string immediately after `CALL PTHIS` | Screen output; returns to byte after NUL | Preserves all GP regs (`AX`, saves `SI` in `CS:temp1`); clobbers flags | Reads `CS:[SI]`, pops return IP, pushes updated IP after trailing `0`. **Not reentrant/ISR-safe** (`CS:temp1`). |
| `DEFINE_GET_STRING` -> `GET_STRING` | `DS:DI` -> buffer, `DX` = buffer size (>1) | Buffer filled w/ NUL-terminated string | Preserves all GP regs (`AX, CX, DI, DX`); clobbers flags | Reads via `INT 16h/00h`, handles Backspace (`JCXZ` guard) and CR (`13`), reserves 1 byte for trailing `0`. |
| `DEFINE_CLEAR_SCREEN` -> `CLEAR_SCREEN` | None | Clears screen & homes cursor `(0,0)` | Preserves `AX, BX, CX, DI, DS`; **CLOBBERS `DX` (left as `0000h`)** & flags! | Reads screen dims from BDA `40h:84h` (rows-1) and `40h:4Ah` (cols), calls `INT 10h/06h` (`BH=07h`) then `INT 10h/02h`. **Bug in `emu8086.inc`:** `DX` is modified and never pushed/popped! |
| `DEFINE_PRINT_NUM` -> `PRINT_NUM` | `AX` = signed 16-bit int | Prints decimal (`-` if `<0`) | Preserves all GP regs (`AX, DX`); clobbers flags | **Requires `DEFINE_PRINT_NUM_UNS`**. Checks `AX==0`, `CMP AX, 0 / JNS`, prints `'-'` & `NEG AX`, calls `PRINT_NUM_UNS`. Works even for `-32768` (`8000h`). |
| `DEFINE_PRINT_NUM_UNS` -> `PRINT_NUM_UNS` | `AX` = unsigned 16-bit int (`0..65535`) | Prints decimal | Preserves all GP regs (`AX, BX, CX, DX`); clobbers flags | Iteratively divides by `BX` (`10000, 1000, 100, 10, 1` via `CS:ten`), suppresses leading zeros via `CX=1`. |

### 3.2 All `inc/*_template.txt` Files
- `__README_IMPORTANT.txt`: Warns that setup overwrites original files in `inc/`, but preserves custom files.
- **Integrated 8086 Assembler Templates:**
  - `0_com_template.txt`: `org 100h` ... `ret`.
  - `1_exe_template.txt`: `data segment` (`pkey db "press any key...$"`), `stack segment` (`dw 128 dup(0)`), `code segment`, sets `DS=ES=data`, prints `pkey`, waits key `INT 21h/01h`, exits `MOV AX, 4C00h / INT 21h`, `end start`.
  - `2_bin_template.txt`: `#make_bin#`, `#LOAD_SEGMENT=0500h#`, `#LOAD_OFFSET=0000h#`, `#CS=0500h#`, `#IP=0000h#`, `#DS=0500h#`, `#ES=0500h#`, `#SS=0500h#`, `#SP=FFFEh#`, `#AX..BP=0000h#`, `HLT`.
  - `3_boot_template.txt`: `#make_boot#`, `org 7c00h`, `INT 19h` (notes `0000:7c00` default `.binf`, 512B limit, no DOS ints).
- **FASM Templates:**
  - `fasm_0_com_template.txt`: `#fasm#`, `name "mycode"`, `org 100h`, demonstrates `0x` hex, case sensitivity, `int 10110b`, `int 10h/13h`, `msg_size = msg_tail - msg`.
  - `fasm_1_exe_template.txt`: `format MZ`, `entry code_seg:start`, `stack 256`, `segment data_seg`, `segment code_seg`, `mov ax, data_seg` (note: **missing `#fasm#`** header in this template, relies on `format MZ` or user).
  - `fasm_2_bin_template.txt`: `#fasm#` + `#make_bin#` + identical register/load directives to `2_bin_template.txt`.
  - `fasm_3_boot_template.txt`: `#fasm#` + `#make_boot#`, `org 7c00h`, `INT 19h`.

---

## 4. Virtual Devices & I/O / Hardware Interrupt Protocol

### 4.1 Transport Architecture (`DEVICES/DEVELOPER/` & `io.*`)
- **I/O Ports File (`c:\emu8086.io`):** Random-access binary file of 65,536 bytes. Port `P` (`0..65535`) maps to 0-based file offset `P` (1-based `P + 1` in VB6 `Open ... For Random Shared As fNum Len = 1`).
  - 16-bit word I/O (`IN AX, P` / `OUT P, AX`) reads/writes little-endian 2 bytes at offsets `P` (low) and `P + 1` (high).
  - Provided SDK wrappers: `io.bas` (VB6), `io.vb` (VB.NET), `io.h` (C/C++), `io.cs` (C#), `io.pas` (Delphi).
  - Single-instance lock (`modSINGLE_INSTANCE.bas`), always-on-top check (`modAlwaysOnTop.bas`, reads `devices_on_top=true` from `emu8086.ini`), window pos persistence (`mWinState.bas`).
- **Hardware Interrupts File (`c:\emu8086.hw`):** First 256 bytes correspond to `INT 00h..FFh`. Writing a non-zero byte at offset `N` (e.g. `255` at `0x90 + 1` in VB6 from `Hardware_Interrupt_Example.zip`) causes emu8086 (when `IF=1`) to invoke IVT vector `N` and reset byte `N` to `00h`.
- **Auto-launch directive (`#start=<exe>#`):** Placed anywhere in source (comments or strings). Launches `<exe>` from `c:\emu8086\devices\` (unless `START_OUTSIDE_DEVICES_FOLDER=true` in `emu8086.ini`). Multiple `#start=...#` directives are supported since v4.05.

### 4.2 Exact Port & Protocol Specs (Verified from `DEVICES/DEVELOPER/sources/*.frm`)

| Device Executable | `#start=` Directive | Port(s) | Width | Polling / Timer | Exact Bit Layout & Protocol |
|---|---|---|---|---|---|
| `Traffic_Lights.exe` | `#start=Traffic_Lights.exe#` | `4` (`4..5`) | 16-bit WORD (read-only by device) | `111 ms` (`timerCars`: `50 ms`) | Bits `0..11` control 12 lamps (`1`=ON, `0`=grey): **B->T**: `0`=Red, `1`=Yellow, `2`=Green; **R->L**: `3`=Red, `4`=Yellow, `5`=Green; **T->B**: `6`=Red, `7`=Yellow, `8`=Green; **L->R**: `9`=Red, `10` (`A`)=Yellow, `11` (`B`)=Green. Bits `12..15` (`C..F`) unused. Cars stop at intersection when their Green bit (`2,5,8,11`) is `0`. |
| `Stepper_motor.exe` | `#start=stepper_motor.exe#` | `7` | 8-bit BYTE (R/W) | `107 ms` | **Bits 0..2:** 3 stator magnets (`bit 0`=right magnet, `bit 1`=center, `bit 2`=left). **Bits 3..6:** unused. **Bit 7 (`80h`):** Ready handshake flag (`1`=ready, set by device after processing a change; CPU writes with bit 7=`0`, polls `TEST AL, 80h / JZ` until device sets bit 7=`1`). State machine maps 4 rotor positions (`0..3`) & 32-pos indicator dot (`CW`/`CCW` half-step & full-step). |
| `Robot.exe` | `#start=robot.exe#` | `9, 10, 11` | 3x 8-bit BYTE | `timerPortReader` + motion timers | **9x6 grid** (`robot_map.dat`, 54 bytes row-major `y=0..5, x=0..8`: `0`=empty, `1..4`=robot `0°/90°/180°/270°`, `7`=wall, `10`=lamp ON, `11`=lamp OFF).<br>**Port 9 (Command, CPU writes):** `0`=nop, `1`=move forward, `2`=turn left (+90° CCW), `3`=turn right (-90° CW), `4`=examine front, `5`=lamp ON, `6`=lamp OFF.<br>**Port 10 (Data, device writes on `examine`):** `0`=empty, `7`=lamp ON, `8`=lamp OFF, `255`=wall/border.<br>**Port 11 (Status, device writes):** `bit 0` (`01h`)=new data in port 10 (note: VB6 code sets bit 0 on examine and never clears it in `set_STATUS_DATA_OLD`, which is commented out!), `bit 1` (`02h`)=busy (`1`=busy, rejects cmds w/ error), `bit 2` (`04h`)=error (`1`=blocked/invalid cmd/lamp already in state). |
| `Simple.exe` | `#start=simple.exe#` | `110, 112` | `110`: BYTE<br>`112`: WORD (`112..113`) | `100 ms` | Bidirectional test bench: UI textboxes `txtOUT_B110` / `txtOUT_W112` write byte/word to ports `110`/`112`; UI readback displays `READ_IO_BYTE(110)` and `READ_IO_WORD(112)`. (UI labels say "read from port 110/112", textbox names `txtIN_B115`/`txtIN_W117` are misleading internal names!). |
| `Thermometer.exe` | `#start=thermometer.exe#` | `125, 127` | 2x 8-bit BYTE | `TimerTime`: `200 ms` (flame on) / `1000 ms` (flame off); `TimerPort127Check` | **Port 125 (R, device writes):** Current temperature `-65..+120` °C encoded as two's complement signed byte (`0..255`). Starts at `txtAirTemperature` (`0` °C) with flame ON.<br>**Port 127 (R/W):** `bit 0` (`01h`) controls heater flame (`1`=ON, `0`=OFF). Clicking GUI button writes `0` or `1` to port `127`. |
| `Printer.exe` | `#start=printer.exe#` | `130` (`130d`) | 8-bit BYTE (R/W) | `200 ms` | CPU writes non-zero ASCII byte to port `130`, then polls `IN AL, 130d / OR AL, 0 / JNZ wait` until device reads byte, prints it, and writes `0` back to port `130`. Control codes: `7`=Beep(300Hz,20ms), `9`=HT (prints 4x LF `10`), `12`=FF (clear page), `13`=CR (`CurrentX=0`; auto-wraps on `ScaleWidth`), others=`Chr(byte)`. |
| `LED_Display.exe` | `#start=led_display.exe#` | `199` (`199..200`) | 16-bit SIGNED WORD | `300 ms` | Reads signed 16-bit integer (`-32768..+32767`) via `READ_IO_WORD(199)`. Displays 5 base-10 7-segment digits + minus indicator (`imgMINUS`). |
| `VGA_STATE.exe` | `#start=VGA_STATE.exe#` | `986` (`03DAh`) | 8-bit BYTE (device writes) | `1000 ms` | Toggles port `986` (`0x03DA` VGA Input Status Register 1) between `255` (`0FFh`) and `0` every 1 second so programs polling bit 3 (`test al, 8`) for vertical retrace do not hang. |
| *(Demo)* `Interrupt.exe` | `#start=Interrupt.exe#` | `111` + `c:\emu8086.hw` | 8-bit BYTE | `100 ms` | In `Hardware_Interrupt_Example.zip`: writes `0FFh` to port `111` every 100ms; button writes `255` to byte `0x90` (`&H90 + 1`) of `c:\emu8086.hw` to trigger `INT 90h`. |

---

## 5. Examples Catalog (`examples/`, 84 `.asm` Files)

1. **Basics & Templates (14):**
   - `1_sample.asm` (direct `B800h` color text), `2_sample.asm` (add/sub), `3_sample.asm` (array sum + binary print), `4_sample.asm` (`CMP`/flags), `5_sample.asm` (hex/bin literals), `HelloWorld.asm` (`INT 21h/09h`), `hello.asm` (char-by-char print), `exetest.asm` (multi-segment EXE), `no-close.asm` (wait key before exit), `include.asm` (`emu8086.inc`), `fasm_compatibility.asm` (`#fasm#` syntax diffs), `z01.asm` (`.data`/`.code`/`.exit` COM), `z02.asm` (`.stack`/`.data`/`.code`/`.exit` EXE), `self_modifying_code.asm` (reads `0000:0040h` / runtime code).
2. **I/O, Keyboard, Mouse & Files (11):**
   - `int21.asm`, `keybrd.asm`, `Count_Key_Presses.asm`, `param.asm` (COM PSP args at `80h`), `paramexe.asm` (EXE PSP args via `DS`/`ES`), `file-operations.asm` (`INT 21h/3Ch..42h`), `attrib.asm` (`INT 21h/43h`), `datefile.asm` (`INT 21h/2Ah,2Ch` + file write), `mouse.asm` (`INT 33h` text), `mouse2.asm` (`INT 33h` pixel drawing), `PrinterDemo.asm` (`INT 21h/05h`).
3. **Strings & Printing (12):**
   - `string.asm` (`emu8086.inc` string I/O), `print.asm` (inline `CALL` string trick), `print_al.asm`, `print_AX.asm`, `print_char_by_char.asm`, `print_hex_digit.asm`, `count_chars.asm`, `convert_to_upper_case.asm`, `reverse.asm`, `palindrome.asm`, `cmpsb.asm`, `cmpsw.asm`, `scasb.asm`, `scasw.asm`, `encrypt_subrotine.asm` (`XLAT` cipher). *(15 files including `cmps*`/`scas*`/`encrypt`)*
4. **Arrays & Sorting (3):**
   - `add_two_arrays.asm`, `matrix.asm` (transpose), `sort.asm` (3-number interactive sort).
5. **Math, BCD, Conversions & Calculators (13):**
   - `0_sample_add_huge_numbers.asm` (32-digit unpacked BCD), `bcd_aaa.asm`, `bcd_aas.asm`, `double_word.asm` (`DD`), `calc.asm`, `Calculator.asm`, `factorial.asm` (0..8!), `fahrenheit.asm`, `float.asm` (`ax+b=0` high-precision software FP), `bin2dec.asm`, `ToBin.asm`, `HexConvertor.asm`, `convert_string_number_to_binary.asm`, `convert_string_to_packed_bcd.asm`. *(14 files)*
6. **Procedures, Far Calls & Stack (6):**
   - `stack.asm`, `loops.asm`, `far_call.asm` (manual IVT `INT 10h` far call), `far_call-2.asm`, `far_call_advanced.asm`, `z03.asm` (nested `PROC` + `CALL FAR`), `z04.asm` (fall-through procs sharing `RET`). *(7 files)*
7. **Interrupts & Timers (2):**
   - `Custom_Interrupt.asm` (installs IVT vector), `timer.asm` (`#make_boot#`, `INT 15h/86h`).
8. **Graphics, Video Pages & Console (6):**
   - `0_sample_vga_graphics.asm` (`INT 10h/13h` rectangle), `pixel.asm` (`INT 10h/0Ch,0Dh`), `colors.asm` (16x16 attribute table), `int10_13.asm` (`INT 10h/13h`), `pages.asm` (4 CGA video pages via `INT 10h/05h`), `scroll.asm` (`INT 10h/06h,07h`).
9. **Virtual Devices (7):**
   - `LED_display_test.asm`, `robot.asm`, `simple_io.asm`, `stepper_motor.asm`, `thermometer.asm`, `traffic_lights.asm`, `traffic_lights2.asm`.
10. **Games & Micro-OS / Boot Tools (5):**
    - `snake.asm` (arrow-key game via `INT 16h/01h`), `micro-os_loader.asm` (`#make_boot#`, loads kernel via `INT 13h`), `micro-os_kernel.asm` (`#make_bin#` at `0800:0000`), `writebin.asm` (DOS CLI utility to write boot/kernel sectors), `bintest.asm` (`#make_bin#` + full `#REG=...#` showcase).

### Extracted Directives & Idioms Across Examples
- **Directives:** `#make_COM#`, `#make_EXE#`, `#make_bin#`, `#make_boot#`, `#fasm#`, `#masm#`, `#start=<device.exe>#`, `#LOAD_SEGMENT=...#`, `#LOAD_OFFSET=...#`, `#CS=...#`, `#IP=...#`, `#DS=...#`, `#ES=...#`, `#SS=...#`, `#SP=...#`, `#AX..BP=...#`, `#AL/#AH..#DL/#DH=...#`, `#MEM=...#`. (Whitespace around `=` is tolerated, e.g., `#cs = 500#` in `robot.asm`).
- **Syntax idioms:** `name "progname"`, simplified MASM segments (`.stack 64h`, `.data`, `.code`, `@data`, `.exit` in `z01.asm`/`z02.asm`), `b.`/`w.` size overrides, `_` digit separators (`0000_0011_0000_1100b`), `sit_end = $`, inline string after `CALL` (`PTHIS` / `print.asm`), `mov ax, 1003h / xor bx, bx / int 10h` to disable blinking for 16 background colors.

---

## 6. Headless Assembly & Build Output Formats (Wine Tests)

Tests conducted in `<scratch_dir>/wine_test/` using Bottles Wine (`$WINE_BIN`, `WINEPREFIX=$WINE_PREFIX`) without modifying `emu8086.ini`:

### 6.1 `FASM.EXE` (Flat Assembler 1.64) via Wine
- **Truly headless:** Works with `DISPLAY`, `WAYLAND_DISPLAY` unset and empty `XDG_RUNTIME_DIR` (`exit=0`).
- **COM test (`test_fasm.asm` -> `test_fasm_headless.com`):** `2 passes, 30 bytes`, clean raw 30-byte binary at specified output path.
- **MZ EXE test (`test_fasm_exe.asm` -> `test_fasm_exe.exe`):** `2 passes, 65 bytes`, clean 65-byte MZ executable.
- **Error behavior:** Non-zero exit code (`2`) with file/line error diagnostics to stdout/stderr.

### 6.2 `emu8086.exe /a <win_dir_path>` via Wine
- **Requires GUI driver:** Without `DISPLAY` and without a Wayland socket (`XDG_RUNTIME_DIR` isolated), fails with `err:winediag:nodrv_CreateWindow Application tried to create a window, but no driver could be loaded` (`exit=1`), producing no files. (`xvfb-run` / `Xvfb` is not installed on this host, though `DISPLAY=:0` / `wayland-0` is active in desktop sessions.)
- **With desktop display (`DISPLAY=:0` or Wayland):** Exits cleanly in `~0.15s` (`exit=0`) without modal dialogs (errors are logged non-interactively as `ERROR: (<line>) ...` in `_emu8086_log.txt`) and batch-assembles all `.asm` files in `<win_dir_path>` into **`C:\emu8086\MyBuild\`** (not the source directory!), appending `_` to the extension (`.com_`, `.exe_`, `.bin_`).
- **Verified `MyBuild/` output artifacts (`hi-world.com_*` & `testemu.com_*`):**
  1. `<name>.com_` (or `.exe_`, `.bin_`): assembled executable binary.
  2. `<name>.com_.~asm`: CRLF source snapshot with `; [SOURCE]: <original_path>` footer.
  3. `<name>.com_.list`: text machine-code listing (`[LINE] LOC: MACHINE CODE SOURCE`).
  4. `<name>.com_.symbol`: tabular symbol table (`Name`, `Offset` 5-digit hex, `Size` decimal or `-1`, `Type` e.g. `LABEL`/`VAR`, `Segment`).
  5. `<name>.com_.debug`: **Array of 24-byte (`<6i`, 6x little-endian `int32`) records**, one per line:
     - `int32[0]`: `text_start` (0-based char offset in LF-normalized editor buffer, 1 byte per newline)
     - `int32[1]`: `text_len` (line length including `\n`)
     - `int32[2]`: `line_index` (0-based)
     - `int32[3]`: `orig_line_index` (0-based)
     - `int32[4]`: `addr_start` (`-1` if non-emitting line/comment/directive, else first IP/offset e.g. `0x0100`)
     - `int32[5]`: `addr_end` (`0` if non-emitting, else inclusive last IP/offset of instruction bytes e.g. `0x0102` for 3-byte `B8 34 12`)
  6. `_emu8086_log.txt`: batch assembly summary log (`STATUS: Assembled in N passes`, output size, listing/symbol status).

---

## 7. Confidence Score & Open Questions

- **Confidence Score: 0.97 / 1.00**
  - Every requested HTML documentation file, `emu8086.inc`, all 8 templates, all 84 `examples/*.asm` files, `INT_VECT`/`BIOS_ROM`, all 8 VB6 virtual device `.frm` sources + `Hardware_Interrupt_Example.zip`, `.debug` binary layout, and live Wine executions of `FASM.EXE` and `emu8086.exe /a` were directly inspected and verified.
- **Open Questions:**
  1. `emu8086.exe` CLI flags: strings show `" /Sa ` alongside `/a`; exact behavior of `/Sa` (likely silent batch assembly override or single-file flag) and whether any flag redirects `/a` output away from `C:\emu8086\MyBuild\` remain unverified without disassembling `emu8086.exe` VB6 P-code/native code.
  2. `MicroAsm.dll` vs `emu8086.exe` internal assembler boundary: exact exported entry points of `MicroAsm.dll` and `diasm.dll` were not inspected (outside scope, but useful if ever calling assembler DLLs directly).
  3. Virtual device `Robot.exe` `bit 0` clear behavior: in `frmRobot.frm`, `set_STATUS_DATA_OLD` is commented out, meaning port 11 bit 0 stays `1` once `examine` has run at least once; worth double-checking if user code relies on clearing or ignoring bit 0.
