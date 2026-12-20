# Web & GitHub Research: EMU8086 Quirks, Classic University Labs & 8086 MCP Design

> External synthesis sourced directly from `AhmadNaserTurnkeySolutions/emu8086` (official docs, `emu8086.inc`, `DEVICES/`, `examples/`), `gurugio/book_assembly_8086`, `prof-oguzergin/mikroislemciler`, `AkdenizOS/CSE-213-Microcontroller-Programming`, `emreeldemir/Emu8086`, `EmreTopcu04/Assembly_Projects`, `Tzesh/x86AssemblyProjects`, `Berkantagur/7SegmentDisplay-MicroprocessorsProject`, `emirkl22/Clock-and-Alarm_Assembly8086`, `Omar136796/CSE341-Microprocessors`, `arttinex/CSE364-Microprocessor-Assembly-Lab`, `mdarikrayhan/Programming-with-Assembly-Language-Sessional`, `YJDoc2/8086-Emulator`, `ZubinGou/8086-emulator`, `citrus-lemon/emu8086`, `adriancable/8086tiny`, `KhaledMahfouz5/8086Studio`, `mdsaifurrahmann/OpCode`, `Amey-Thakur/8086-ASSEMBLY-LANGUAGE-PROGRAMS`, `peterkaminski/pkintvmcp`, `debugmcp/mcp-debugger`, `mario-andreschak/mcp-gameboy`, `signal-slot/mcp-gdb`, and `m4rba4s/mcp_debugger`.

---

## 1. EMU8086 Dialect Quirks & Compatibility Matrix (Web/GitHub-Verified)

emu8086 presents itself as MASM/TASM-compatible, yet its custom two-pass assembler and emulator behave as a **hybrid 8086/80186 dialect** with proprietary directives, simulated BIOS stubs, and specific silent traps.

### 1.1 Assembler Syntax Differences (emu8086 vs MASM/TASM vs FASM vs NASM vs OSS Interpreters)

| Feature / Construct | emu8086 Integrated Assembler | MASM / TASM | FASM (`#fasm#` mode) | NASM | OSS JS/Rust (`YJDoc2`, `citrus-lemon`) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Memory vs Offset (`MOV AX, var`)** | `MOV AX, var` loads **value** at `var`; `OFFSET var` / `LEA` loads address | Same (`MOV AX, var` = value) | **Inverted**: `MOV AX, var` loads **offset**; `MOV AX, [var]` loads **value** (`OFFSET` is error) | **Inverted**: `var` = offset, `[var]` = value | `YJDoc2` uses `offset label` |
| **Size Overrides** | `BYTE PTR` / `WORD PTR`, plus proprietary **`b.`** / **`w.`** (e.g., `mov w.[bx], 1234h`) | `BYTE PTR` / `WORD PTR` only (`b.`/`w.` invalid) | `byte` / `word` without `ptr` (`mov byte [m1], al`) | `BYTE` / `WORD` (no `PTR`) | `byte` / `word` |
| **`ASSUME` Directive** | **Ignored.** Must attach explicit `CS:`, `DS:`, `ES:`, `SS:` prefixes when segment != `DS` (or `SS` for `BP`) | Enforced to auto-emit segment override prefixes | Not used (explicit prefixes) | Does not exist | Explicit prefix or default `DS`/`SS` |
| **Segmentless `.COM`** | Allowed with just `ORG 100h` (auto-selects `#make_COM#`) | Requires `CSEG SEGMENT ... ORG 100h ... END start` | `org 100h` flat binary | `ORG 100h` + `BITS 16` | `YJDoc2` uses `set <ds>` directive |
| **Uninitialized Data (`DB ?`, `DW ?`)** | **Zero-initialized (`0`)** in output binary | Trailing `?` omitted from binary on disk | Uninitialized unless followed by defined data | `RESB` / `RESW` | `[size]` zero-initialized |
| **Case Sensitivity** | **Case-insensitive** (labels & opcodes) | Case-insensitive (unless `/ML`) | **Case-sensitive** (`d` and `D` are distinct) | Case-sensitive | `YJDoc2`: **labels case-sensitive**, opcodes insensitive |
| **80186+ Extensions** | **Allows `SHL reg, imm > 1`** and **`PUSH imm`** (`6A ib` / `68 iw`) | Rejected under strict `.8086` mode | Allowed depending on CPU mode | Rejected under `CPU 8086` | Varies |
| **`LABEL` & `comment *` & `=`** | `LABEL` discouraged (`TEST1:` + `MOV DX, TEST1`); `comment * ... *` supported; `=` redefinition buggy (`X=8` then `X=6` keeps `8`) | Full `LABEL`, `comment`, reassignable `=` | `comment` **unsupported** | `%assign` reassignable | Unsupported |
| **2D Indexed Syntax** | `Dots[BX][SI]` and `[BX+SI+disp]` equivalent | Supported | Must write `[Dots+bx+si]` | `[Dots+bx+si]` | `YJDoc2` uses `[bx, si, disp]` |
| **Pre-compiler Directives (`#...#`)** | `#make_com#`, `#make_exe#`, `#make_bin#`, `#make_boot#`, `#fasm#`, `#start=dev.exe#`, `#LOAD_SEGMENT=...#`, `#AX=...#`, `#MEM=seg:off,hex#` + `.BINF` sidecar | Must be commented out | `#fasm#` is emu8086 IDE switch | Errors unless commented | Ignored unless custom-parsed |

### 1.2 Runtime, Interrupt & Hardware Quirks (Top Exam & Lab Traps)

1. **Simulated BIOS Calls via `FFFFCDxx` (`memory.html`)**:
   - emu8086 loads `INT_VECT` at `0000:0000` (`00000h-00415h`) and `BIOS_ROM` at `F400:0000` (`0F4000h-10FFEFh`), placing 4-byte pseudo-opcodes `FFFFCDxx` (`BIOS DI`) at interrupt targets (default stub `FFFFCDFF` at `F400:0100`).
   - A clean-room emulator should trap `INT n` in HLE *and* populate stub `IRET`/trap vectors in `0000:0000-03FF` so programs inspecting or hooking IVT via `INT 21h/25h` & `35h` work authentically.

2. **Segment Initialization & `.COM` vs `.EXE` Exit Traps**:
   - Illegal ISA pattern: `MOV DS, 2000h` / `MOV DS, @DATA` fails; must load via GP register (`MOV AX, @DATA; MOV DS, AX`).
   - In `.COM` (`ORG 100h`), `CS=DS=ES=SS`, `SP=FFFEh` with `0000h` pushed (pointing to `INT 20h` at `CS:0000`), so `RET` exits cleanly *only* if stack and `SS` remain balanced. In `.EXE`, `DS`/`ES` start at the **PSP** (not `@DATA`), and `RET` crashes; must exit with `MOV AX, 4C00h / INT 21h`.
   - In `#make_bin#`, defaults are `CS=DS=SS=ES=0100h, IP=0000h` (unless `.BINF` overrides).

3. **`DIV` / `IDIV` Overflow & Stale `AH`/`DX` Trap (Classic Quiz Trap)**:
   - 8-bit `DIV r/m8` divides **`AX`** (`AL` quotient, `AH` remainder); 16-bit `DIV r/m16` divides **`DX:AX`** (`AX` quotient, `DX` remainder).
   - Forgetting `XOR AH, AH` between consecutive `DIV BL` calls (tested verbatim in `AkdenizOS/Examples/quizzes.pdf`), or forgetting `XOR DX, DX` / `CWD` (`IDIV`), causes wrong quotients or **INT 00h Divide Overflow**.
   - **Silent emu8086 bug:** `DIV [addr]` without size prefix silently assembles as `DIV BYTE PTR [addr]` instead of rejecting ambiguous operand size.

4. **`LOOP` Short-Jump Range, `CX=0` Wrap & Nested Counter Clobbering**:
   - `LOOP` / `LOOPE` / `LOOPNE` / `JCXZ` and conditional jumps only support signed 8-bit offsets (`-128..+127` bytes). Fix: `DEC CX / JZ done / JMP loop_start`.
   - `LOOP` always decrements full 16-bit `CX`; entering with `CX=0` runs **65,536 iterations**, and nested loops without `PUSH CX / POP CX` (or saving in `SI`) clobber the outer counter (tested in `quizzes.pdf`).

5. **`PUSH OFFSET` Sign-Extension Bug & 16-Bit Stack**:
   - `PUSH AL` / `POP BL` is illegal (16-bit only).
   - **Verified emu8086 assembler bug:** When a variable's offset is `0080h..00FFh` (e.g. `00B5h`), `PUSH OFFSET msg` encodes as `6A B5` (`PUSH imm8`), which sign-extends to `FFB5h` on the stack! Fix: `LEA AX, msg; PUSH AX`.

6. **String Ops (`LODSB`/`STOSB`/`MOVSB`), `INT 21h` & `emu8086.inc` Traps**:
   - `STOS`/`SCAS` use `ES:[DI]` (forgetting `MOV ES, AX` in `.EXE` corrupts PSP); `DF` (`CLD`/`STD`) sets direction.
   - `INT 21h / AH=09h` expects **`'$'` (`24h`)**, whereas `emu8086.inc` `PRINT_STRING` / `GET_STRING` expect **`0` (`NULL`)** via `INT 10h/0Eh`.
   - `INT 21h / AH=0Ah` buffered input uses `[+0]=max_len, [+1]=actual_len, [+2..]=chars, 0Dh` (not `$`-terminated!).
   - `INT 21h / AH=01h, 02h` clobber `AL` (`AH=02h` sets `AL = DL`).
   - `emu8086.inc`: `SCAN_NUM` returns signed 16-bit integer in **`CX`** (not `AX`!), `PRINT_NUM` prints signed **`AX`** and **requires `DEFINE_PRINT_NUM_UNS`**, and `DEFINE_*` macros must sit inside `CS` after `RET`/`INT 21h 4Ch` (before `END`).
   - `DB` string literals exceeding ~1010 chars trigger `"Unterminated string"`; indirect memory access allows only `[BX]`, `[SI]`, `[DI]`, `[BP]` (`[BP]` defaults to `SS:`).

7. **Virtual Hardware & `Emulation_Kit.exe` Port Map**:
   - **Built-in emu8086 devices** (`c:\emu8086.io` 64KB byte file, `c:\emu8086.hw` 256-byte IRQ triggers):
     - Port `4` (word): `Traffic_Lights.exe` (bits `0..11` = 12 lamps).
     - Port `7` (byte): `Stepper_motor.exe` (bits `0..2` = 3 coils; bit `7` on `IN` = ready).
     - Ports `9, 10, 11` (bytes): `Robot.exe` (9=cmd `0..6`, 10=sensor `0/7/8/255`, 11=status bits `0:data, 1:busy, 2:err`).
     - Ports `110, 112`: `Simple.exe` (byte/word R/W).
     - Ports `125` (in), `127` (out): `Thermometer.exe` (signed temp in `AL`, heater `1/0`).
     - Port `199` (word): `LED_Display.exe` (signed `-32768..32767`).
     - Port `130` (byte): `Printer.exe` (ASCII out; cleared to `0` when ready).
   - **Turkish University `Emulation_Kit.exe` Port Map** (verified across `AkdenizOS`, `emreeldemir`, `EmreTopcu04`, `Tzesh`, `Berkantagur`, `emirkl22`):
     - **`2000h..2027h` (40 bytes)**: 40-column x 7-row Dot Matrix Display (1 byte/column, bits `0..6` = rows).
     - **`2030h..2037h` (8 bytes)**: 8-digit 7-Segment Display (common-cathode bitmask: `0=3Fh, 1=06h, 2=5Bh, 3=4Fh, 4=66h, 5=6Dh, 6=7Dh, 7=07h, 8=7Fh, 9=6Fh, -=40h`).
     - **`2040h..204Fh` & `2050h..205Fh` (2x16 bytes)**: 2-row x 16-col ASCII LCD Display.
   - Ports `>= 256` (all `Emulation_Kit` ports) **must** use `MOV DX, port / OUT DX, AL` (`IN`/`OUT` only accept `AL`/`AX` and `imm8` or `DX`).

---

## 2. Classic 5-Lab Progression & University Exam/Project Taxonomy

### 2.1 Turkish University Curriculum (CSE-213 / CEN212 / Microprocessors)

Verified across `AkdenizOS/CSE-213-Microcontroller-Programming` (2022–2025), `emreeldemir/Emu8086`, and `EmreTopcu04/Assembly_Projects`:

| Lab | Core Topic | Concrete Assignment Pattern | Key Skills & Traps |
| :--- | :--- | :--- | :--- |
| **Lab 1** | **Registers, Segment Override & Memory Transfer** | Point `DS` to `2000h`, fill `DS:[2000h..]` with `1..N` (2024 variant: double value after `M` steps), compute 16-bit sum at `DS:[2000h+N]`. | `MOV DS, DI`, `[DI]`, `INC`, `ADD`, `LOOP`, byte vs 16-bit sum (`N > 22` overflows 8-bit). |
| **Lab 2** | **Branching, Flags & Loop Math** | Check `isPrime` (`DIV BL`, `BL=2..N-1`) and `isSquare` (`MUL BL`). *(2024 variant: `MOV`/`XCHG`/`LEA`/`PUSH`/`POP` data movement.)* | `DIV`, `MUL`, `CMP`, `JE`, `MOV AH, 0` before `DIV`, `JB`/`JA` vs `JL`/`JG`. |
| **Lab 3** | **Multi-Precision Math & Euclidean GCD/Factorial** | **32x32-bit multiply** (`11223344h * 55667788h` little-endian at `2000h..2007h` -> 64-bit `ADC` chain `R1..R4`). **2024 variant:** Euclidean **GCD** (`DIV` remainder loop) + **Factorial(GCD)**. | `MUL BX` (`DX:AX`), `ADC` carry chain, little-endian layout, `DIV` remainder loop. |
| **Lab 4** | **Arrays, Indexed Addressing & Validation** | Generate `N`-element recurrence (`14 < N < 26`): `F_1=0, F_2=1`, odd `F_{n-1}-F_{n-2}`, even `F_{n-1}+F_{n-2}`; print error via `INT 10h/0Eh` (`LODSB`) if out of bounds. | `ARRAY[SI-2]`, `DIV` parity check, `JB`/`JA`, `DUP(0)`, `INT 10h/0Eh`. |
| **Lab 5** | **Virtual I/O: Scrolling Dot-Matrix Banner** | `#start=Emulation_Kit.exe#`: render 5-col bitmap glyphs (`Dots DB ...`) to ports `2000h..2027h`, add `CX` delay loop, wrap `DX > 2027h -> 2000h` to scroll infinitely. | `OUT DX, AL`, 2D indexing `Dots[BX][SI]`, `LOOPNE`, wrap-around logic. |
| **Lab 6/7** *(Ext.)* | **Live Digital Clock (7-Seg) & Strings** | **Clock:** `INT 21h/2Ch` -> split `CH/CL/DH` via `DIV 10` -> 7-seg lookup -> `OUT` to `2030h..2037h` (`HH-MM-SS`). **Strings:** Palindrome (`INT 21h/0Ah` + two pointers or `PUSH`/`POP` stack reversal). **Calc:** Two-digit ops with `>99` overflow error. | `INT 21h` (`01h, 09h, 0Ah, 2Ch`), `XOR AH, AH` before `DIV`, stack reversal. |

### 2.2 International 5-Lab Progression (BRAC `CSE341`, Southeast `CSE364`, BAUET `CSE-3222`, Mumbai `CSL501`)

1. **Lab 1 — Registers, Arithmetic & Array Stats**: Swap without temp (`ADD`/`SUB` or `XOR`), `MIN`/`MAX`/`AVG`, even/odd count via `TEST AL, 1`, 16-bit `MUL`/`DIV`.
2. **Lab 2 — DOS Console I/O, ASCII & Flags**: `INT 21h` (`01h`/`02h`/`09h`/`0Ah`), case conversion (`+/- 20h`), masked password (`07h` + `'*'`), hex-digit conversion, flag inspection (`80h+80h` -> `CF/OF/SF/ZF/PF/AF`).
3. **Lab 3 — Branching, Loops & Patterns**: Arithmetic series, repeated-addition multiply, leap year, triangle validity, ASCII boxes & number triangles.
4. **Lab 4 — Arrays, Sorting & Base Conversion**: Forward/backward traversal (`ADD SI, 2` for `DW`), bubble/selection sort, binary search, decimal-to-binary (`SHL`/`ADC`) and hex (`ROL 4`) conversion.
5. **Lab 5 — Procedures, Macros, Stack & Integrated I/O**: `PROC NEAR` + `CALL`/`RET`, `[BP+4]` stack frames, `PUSHF`/`POPF`, nested calls, or virtual-device console (`Traffic_Lights` port `4`, `Thermometer` `125/127`, `Stepper` `7`, `LED` `199`).

### 2.3 Classic Exam Question Patterns & Capstone Projects

- **Exam / Quiz Archetypes (`AkdenizOS/Examples/quizzes.pdf`)**:
  - *Code tracing*: nested `LOOP` clobbering/restoring `CX` via `SI`, `Dots[BX][SI]` lookup, array loop with `[di+3]`.
  - *Bug spotting*: missing `XOR AH, AH` before second `DIV BL`; illegal 2-operand `DIV BX, 5` + `INC SI` by 1 instead of 2 on `DW` array; word vs byte mismatch.
  - *Live coding*: second-largest in zero-terminated array (`BL`/`DL`), in-place `XCHG` reversal, `TEST BL, 80h` binary print.
- **Capstone / Project Archetypes (`Tzesh`, `Berkantagur`, `emirkl22`, `arttinex`)**:
  - Digital Clock + Alarm (`2030h-2037h` + `B800h` `"Alarm!"`), Dot-Matrix Maze (`2000h-2027h` + `INT 16h` arrow keys `48h/50h/4Bh/4Dh`), Number Guessing Game (`2040h-205Fh` LCD + `INT 1Ah` tick RNG), Multi-Digit Calculator / ATM / Merit List, Traffic/Thermostat/Stepper Controller.

---

## 3. 8086 Emulator & MCP Server Design Synthesis

### 3.1 Lessons from Open-Source 8086 Emulators

| Project | Architecture | Key Strengths | Pitfalls to Avoid |
| :--- | :--- | :--- | :--- |
| **`KhaledMahfouz5/8086Studio`** (Rust, 7 crates) | `studio-isa`, `studio-asm` (with source map), `studio-cpu` (`no_std`), `studio-bios`, `studio-fmt` (`.com`/`.exe`/`.bin`/`.binf`), `studio-debug` | Clean separation of pure CPU core vs BIOS/IO host; full `.binf` + source map support | N/A (gold-standard Rust layout) |
| **`mdsaifurrahmann/OpCode`** (Rust + SwiftUI) | Checkpointed CPU + delta snapshots | **Reverse stepping (`Undo Step`)**, `Step Over`, `Run to Here` | N/A |
| **`Amey-Thakur/...` (JS)** | ISA-aware assembler + simulator | **2010 conformance tests**, edit-distance typo hints, **ISA-generation diagnostics** (`MOVZX` -> explain 80386 vs 8086) | JS-only |
| **`YJDoc2/8086-Emulator`** (Rust + WASM) | AST/Statement interpreter over 1MB RAM | Clean CLI `-i` + `int 3` breakpoints | **No machine code in RAM**: breaks `.COM`/`.EXE`, `CALL`/`RET` address math, IVT/ISRs, self-modifying code; non-standard syntax (`[bx, si]`) |
| **`ZubinGou/8086-emulator`** (Python) | BIU/EU + CLI/GUI + DOS `DEBUG` clone | Dual mode (headless `-n` vs interactive `A/D/R`), 50+ `.asm` tests | Subset MASM5 parser |
| **`adriancable/8086tiny`** (C) | True 8086 VM + BIOS + IVT + VGA/disk | Authentic 1MB opcode execution | No source-line map, emu8086 `#...#` directives, or lab ports (`2000h..`) |

**Architecture Takeaway:** Combine **authentic 1MB flat-RAM machine-code execution** (assembled with full **source-line <-> `CS:IP` + symbol map** and `emu8086` compat warnings) with **HLE BIOS/DOS interrupts** (`10h, 15h, 16h, 1Ah, 20h, 21h, 33h`) and **stateful virtual I/O ports** (`0..FFFFh`).

### 3.2 MCP Debugger Design Patterns (`debugmcp`, `pkintvmcp`, `mcp-gameboy`, `mcp-gdb`)

1. **Delta-Aware Stop Snapshots (`debugmcp/mcp-debugger`)**: Every `step`/`run`/`run_until` stop returns `reason`, `CS:IP`, `source_line`, disassembled instruction, **changed registers & flags diff** (full state on initial stop), top stack words, and new console output in a single response.
2. **Trace Ring Buffer + Reverse Stepping (`pkintvmcp` + `OpCode`)**: Circular execution trace (`CS:IP`, mnemonic, reg/flag deltas) plus optional checkpointed `step_back` so an agent can diagnose where `AH` or `CX` got clobbered without 500 single-steps.
3. **Symbol/Condition Breakpoints & Cycle Watchdogs (`debugmcp` + `emu8086`)**: Break by `source_line`, `label`, `CS:IP`, memory/port watchpoint, or expression (`AX == 0`, `ZF == 1`), with a mandatory `max_steps` budget (default `100_000`) so infinite-loop Labs 5/6/7 terminate deterministically.
4. **Decoded Virtual Displays & Port Journal (`mcp-gameboy`)**: Return decoded peripheral state (80x25 `B800h` text grid, 7-seg `"23-51-42"`, 40x7 dot-matrix ASCII bitmap, 2x16 LCD lines, Traffic/Thermometer/Stepper/Robot state) plus `(step, ip, port, dir, val)` I/O journal for automated grading.
5. **Deterministic Input & RTC Injection (`ZubinGou` + `debugmcp`)**: Pre-seed `stdin_keys` / scan codes (`48h`/`50h`/`4Bh`/`4Dh`) for `INT 21h`/`INT 16h` and optional fixed `rtc_time` for `INT 21h/2Ch`.
6. **Pedagogical Linter (`assemble` / `lint`)**: Flag emu8086-only extensions (`SHL reg, imm`, `b.`/`w.`) and top traps (`PUSH OFFSET` `0080h-00FFh`, ambiguous `DIV [mem]`, missing `DEFINE_PRINT_NUM_UNS`, `SCAN_NUM` result in `CX`, missing `'$'` on `0Ah` buffer, `MOVZX`/386 opcodes).

### 3.3 Recommended Minimal 8086 MCP Tool Surface (`~14` Tools)

- **Assemble & Session**: `asm_compile` (bytes, listing, line/symbol map, lint warnings), `session_create`, `session_load`, `session_reset`, `session_close`
- **Execution**: `step(n=1)`, `step_over`, `step_back`, `run(max_steps=100000)`, `run_until(address | label | line | condition)`, `set_breakpoint` / `clear_breakpoints`
- **Inspection & I/O**: `get_state` (regs/flags/stack), `read_memory(seg, off, len)`, `disassemble(seg, off, count)`, `get_trace(last_n)`, `push_input(text | scan_codes)`, `get_console_output()`, `get_devices(filter)` & `get_io_journal()`

---

## 4. Confidence Score & Open Questions

- **Confidence Score:** **0.95 / 1.00**
  - Dialect quirks, `emu8086.inc` traps, IVT/`FFFFCDxx`, and built-in I/O ports verified directly against `AhmadNaserTurnkeySolutions/emu8086` official HTML docs, `inc/emu8086.inc`, and `examples/`.
  - Turkish university Lab 1–7 curriculum, `Emulation_Kit.exe` port map (`2000h-2027h`, `2030h-2037h`, `2040h-205Fh`), and quiz/exam traps verified directly against `AkdenizOS/CSE-213-Microcontroller-Programming` PDFs/ASM, `emreeldemir/Emu8086`, `EmreTopcu04`, `Tzesh`, `Berkantagur`, and `emirkl22`.
  - International 5-lab progression, OSS 8086 emulators, and MCP debugger patterns verified directly against `Omar136796`, `arttinex`, `mdarikrayhan`, `KhaledMahfouz5/8086Studio`, `mdsaifurrahmann/OpCode`, `Amey-Thakur`, `YJDoc2`, `ZubinGou`, `pkintvmcp`, `debugmcp/mcp-debugger`, and `mcp-gameboy`.
- **Open Questions:**
  1. Does `Emulation_Kit.exe` expose any input ports at `2060h+` (e.g. switches/keypad)? Public Turkish repos only use `2000h-2027h`, `2030h-2037h`, and `2040h-205Fh`; inspecting `EmulationKit.zip` locally would confirm 100%.
  2. For 8086 lab/course workflows, should the custom Linux 8086 assembler/MCP default to **emu8086 MASM-like mode** (with an optional `#fasm#` mode and `emu8086.inc` built-in) so slide examples and Turkish labs run verbatim?
