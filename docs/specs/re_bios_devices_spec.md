# emu8086 v4.08 Reverse Engineering Specification: BIOS/IVT, Memory Map, Virtual Devices, Templates & `emu8086.inc`

**Target Installation:** `$WINEPREFIX/drive_c/emu8086/`  
**Goal:** Bit-for-bit parity with emu8086 v4.08 across initial memory images, BIOS/DOS hypercall stubs, I/O & hardware-interrupt IPC, bundled virtual devices, startup templates, and `emu8086.inc`.

---

## 1. `INT_VECT` (1,045 bytes / `0x0415`)

Loaded verbatim at physical address `00000h..00414h` (`0000:0000..0040:0014`).
- Bytes `0x0000..0x03FF` (1,024 bytes): 256 real-mode IVT vectors (`00h..FFh`), 4 bytes each (`offset_lo, offset_hi, seg_lo, seg_hi`).
- Bytes `0x0400..0x0414` (21 bytes): initial BIOS Data Area (`0040:0000..0040:0014`).

### 1.1 Interrupt Vector Table (`0000:0000 .. 0000:03FF`)

All 256 vectors are populated (none are `0000:0000`). Any vector not explicitly listed below points to the default unhandled interrupt stub `F400:0100` (phys `F4100h`, raw bytes `00 01 00 F4`).

| INT | IVT Offset | Raw Bytes (LE) | Seg:Off | Phys Addr | Function / Target |
|---|---|---|---|---|---|
| `00h` | `0x0000` | `70 01 00 F4` | `F400:0170` | `F4170h` | CPU Divide Error |
| `04h` | `0x0010` | `80 01 00 F4` | `F400:0180` | `F4180h` | CPU `INTO` Overflow |
| `10h` | `0x0040` | `90 01 00 F4` | `F400:0190` | `F4190h` | BIOS Video Services |
| `11h` | `0x0044` | `D0 01 00 F4` | `F400:01D0` | `F41D0h` | BIOS Get Equipment List |
| `12h` | `0x0048` | `A0 01 00 F4` | `F400:01A0` | `F41A0h` | BIOS Get Memory Size |
| `13h` | `0x004C` | `B0 01 00 F4` | `F400:01B0` | `F41B0h` | BIOS Disk Services |
| `15h` | `0x0054` | `E0 01 00 F4` | `F400:01E0` | `F41E0h` | BIOS System Services |
| `16h` | `0x0058` | `C0 01 00 F4` | `F400:01C0` | `F41C0h` | BIOS Keyboard Services |
| `17h` | `0x005C` | `00 04 00 F4` | `F400:0400` | `F4400h` | BIOS Printer Services |
| `19h` | `0x0064` | `00 00 FF FF` | `FFFF:0000` | `FFFF0h` | BIOS Bootstrap / Reboot (aliases `F400:BFF0`) |
| `1Ah` | `0x0068` | `60 01 00 F4` | `F400:0160` | `F4160h` | BIOS Time / RTC Services |
| `1Eh` | `0x0078` | `C7 AF 00 F4` | `F400:AFC7` | `FEFC7h` | Diskette Parameter Table (data pointer) |
| `20h` | `0x0080` | `50 01 00 F4` | `F400:0150` | `F4150h` | DOS Program Terminate |
| `21h` | `0x0084` | `00 02 00 F4` | `F400:0200` | `F4200h` | DOS Function Dispatcher |
| `33h` | `0x00CC` | `00 03 00 F4` | `F400:0300` | `F4300h` | Mouse Driver Functions |
| All others (`01h..03h`, `05h..0Fh`, `14h`, `18h`, `1Bh..1Dh`, `1Fh`, `22h..32h`, `34h..FFh`) | `INT*4` | `00 01 00 F4` | `F400:0100` | `F4100h` | Default unhandled interrupt stub (`INT FFh` hypercall) |

### 1.2 Initial BIOS Data Area (`0040:0000 .. 0040:0014`)

Exact 21-byte tail of `INT_VECT` (`0x0400..0x0414`):
```text
0400: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
0410: 23 00 00 80 02
```

Decoded fields:
- `0040:0000..000F` (16 bytes): `00` (COM1..COM4 and LPT1..LPT4 base I/O addresses all `0000h`).
- `0040:0010` (`WORD`, LE `23 00` = `0023h` = `0000_0000_0010_0011b`): Equipment word (`INT 11h`):
  - Bit 0 = `1`: Booted from floppy / IPL floppy present
  - Bit 1 = `1`: Math coprocessor installed
  - Bit 2 = `0`: PS/2 mouse bit in BDA is 0 (even though `INT 33h` vector is installed)
  - Bits 5..4 = `10b`: Initial video mode 80x25 CGA color
  - Bits 7..6 = `00b`: 1 floppy drive
  - Bits 15..8 = `00h`: 0 serial/parallel/game ports
- `0040:0012` (`BYTE`, `00h`): Reserved.
- `0040:0013` (`WORD`, LE `80 02` = `0280h` = `640`): Contiguous base memory in KB (`INT 12h`).

### 1.3 Dynamically Maintained BDA Fields (`0040:004A..0084`)

Unless `NO_SYS_INFO` is present in `custom_memory_map.inf`, the emulator maintains:
- `0040:004A` (`WORD`): Number of screen columns (docs cite `0032h` = 50 default screen width; 80x25 mode sets `0050h`).
- `0040:004E` (`WORD`): Active video page start offset in `B800h` (default `0000h`).
- `0040:0050..005F` (8 `WORD`s): `(col, row)` cursor position for video pages `0..7` (default `0000h`).
- `0040:0062` (`BYTE`): Active video page number (default `00h`).
- `0040:0084` (`BYTE`): Screen rows minus 1 (docs cite `13h` = 19 -> 20 rows default; 80x25 mode sets `18h` = 24 -> 25 rows).

---

## 2. `BIOS_ROM` (49,147 bytes / `0xBFFB`)

Loaded verbatim at physical address `F4000h..FFFFAh` (`F400:0000..F400:BFFAh`).
All bytes outside the 8 regions below are `0x00`. Notably, **no VGA/CGA ROM bitmap font tables exist inside `BIOS_ROM`**.

### 2.1 Hypercall Instruction Encoding

Every BIOS/DOS service stub uses a 5-byte sequence:
```text
FF FF CD <int_num> CF
```
- `FF FF`: Hypercall prefix (disassembled in emu8086 as `BIOS DI <int_num>`, where `0xFF 0xFF` acts as an emulator trap prefix rather than standard 8086 `INC`/`CALL`/`JMP` `/7`).
- `CD <int_num>`: `INT <int_num>` opcode operand identifying which emulator-native interrupt handler to execute.
- `CF`: `IRET` instruction executed after the host hypercall handler completes (returning to caller's `CS:IP` and restoring `FLAGS`).

### 2.2 Complete Non-Zero Regions of `BIOS_ROM`

| File Offset | Logical (`F400:...`) | Phys Addr | Exact Bytes (Hex) | Meaning / Disassembly |
|---|---|---|---|---|
| `0x0000..0x0001` | `F400:0000` | `F4000h` | `AA 55` | ROM signature bytes (`AA 55`, byte-swapped `55 AA`) |
| `0x0100..0x0104` | `F400:0100` | `F4100h` | `FF FF CD FF CF` | Default unhandled interrupt stub (`BIOS DI FFh; IRET`) |
| `0x0150..0x0154` | `F400:0150` | `F4150h` | `FF FF CD 20 CF` | `INT 20h` stub |
| `0x0160..0x0164` | `F400:0160` | `F4160h` | `FF FF CD 1A CF` | `INT 1Ah` stub |
| `0x0170..0x0174` | `F400:0170` | `F4170h` | `FF FF CD 00 CF` | `INT 00h` stub |
| `0x0180..0x0184` | `F400:0180` | `F4180h` | `FF FF CD 04 CF` | `INT 04h` stub |
| `0x0190..0x0194` | `F400:0190` | `F4190h` | `FF FF CD 10 CF` | `INT 10h` stub |
| `0x01A0..0x01A4` | `F400:01A0` | `F41A0h` | `FF FF CD 12 CF` | `INT 12h` stub |
| `0x01B0..0x01B4` | `F400:01B0` | `F41B0h` | `FF FF CD 13 CF` | `INT 13h` stub |
| `0x01C0..0x01C4` | `F400:01C0` | `F41C0h` | `FF FF CD 16 CF` | `INT 16h` stub |
| `0x01D0..0x01D4` | `F400:01D0` | `F41D0h` | `FF FF CD 11 CF` | `INT 11h` stub |
| `0x01E0..0x01E4` | `F400:01E0` | `F41E0h` | `FF FF CD 15 CF` | `INT 15h` stub |
| `0x0200..0x0204` | `F400:0200` | `F4200h` | `FF FF CD 21 CF` | `INT 21h` stub |
| `0x0300..0x0304` | `F400:0300` | `F4300h` | `FF FF CD 33 CF` | `INT 33h` stub |
| `0x0400..0x0404` | `F400:0400` | `F4400h` | `FF FF CD 17 CF` | `INT 17h` stub |
| `0xAFAF..0xAFC6` | `F400:AFAF` | `FEFAFh` | `2D 64 69 73 6B 65 74 74 65 20 63 6F 6E 74 72 6F 6C 6C 65 72 00 00 00 00` | ASCII `"-diskette controller\0\0\0\0"` |
| `0xAFC7..0xAFD1` | `F400:AFC7` | `FEFC7h` | `DF 02 25 02 12 1B FF 54 F6 0F 08` | `INT 1Eh` Diskette Parameter Table (11 bytes) |
| `0xBFF0..0xBFFA` | `F400:BFF0` | `FFFF0h` | `FF FF CD 19 CF 72 65 62 6F 6F 74` | `BIOS DI 19h; IRET` (`FFFF:0000`) + ASCII `"reboot"` (6 bytes, no NUL) |

### 2.3 Diskette Parameter Table (`F400:AFC7`) Breakdown

| Offset | Value | Meaning |
|---|---|---|
| `+00h` | `DFh` | Step rate (3ms) / head unload time |
| `+01h` | `02h` | Head load time (4ms) / DMA mode (`0`) |
| `+02h` | `25h` | Motor-off wait (37 ticks = ~2s) |
| `+03h` | `02h` | Bytes per sector (`2` => 512 bytes) |
| `+04h` | `12h` | Sectors per track (`18` => 1.44MB 3.5") |
| `+05h` | `1Bh` | Inter-sector gap length |
| `+06h` | `FFh` | Data length |
| `+07h` | `54h` | Format gap length |
| `+08h` | `F6h` | Format fill byte |
| `+09h` | `0Fh` | Head settle time (15 ms) |
| `+0Ah` | `08h` | Motor start time (`8` * 1/8s = 1s) |

---

## 3. Global Memory Map, `default.binf`, and `emu8086.ini`

### 3.1 Physical Memory Map (`00000h .. 10FFEFh`)

| Physical Range | Size | Usage |
|---|---|---|
| `00000h - 003FFh` | 1,024 B | Interrupt Vector Table (from `INT_VECT[0..1023]`) |
| `00400h - 004FFh` | 256 B | BDA / System Information Area (`INT_VECT[1024..1044]` + dynamic video/cursor fields) |
| `00500h - 9FFFFh` | 654,080 B | Free conventional RAM for user programs (`.COM`, `.EXE`, `.BIN`, boot sector at `07C00h`) |
| `A0000h - B0FFFh` | 69,632 B | VGA / graphics video memory (used by `INT 10h` mode `13h`) |
| `B1000h - B7FFFh` | 28,672 B | Reserved (unused) |
| `B8000h - BFFFFh` | 32,768 B | CGA text video memory: 8 pages x `1000h` (4,096) bytes each |
| `C0000h - F3FFFh` | 212,992 B | Reserved |
| `F4000h - 10FFEFh` | ~112 KB | ROM BIOS (`BIOS_ROM` loaded at `F4000h`, reset vector `FFFF0h` = `F400:BFF0` / `FFFF:0000`) |

**Custom Memory Map (`custom_memory_map.inf`):** If present in root directory, overrides default loading with lines `<hex_addr> - <filename>` (physical hex or `SEG:OFF`). Optional line `NO_SYS_INFO` disables BDA updates in `00400h..00500h`.

### 3.2 `default.binf` Exact Format & Defaults

Used whenever a `.bin`/`.com` binary lacks a companion `<name>.binf`. **Line numbers are positional** (parsed by 1-based line index regardless of comments):

| Line | Default Hex | Field |
|---|---|---|
| 1 | `0100` | Load segment |
| 2 | `0000` | Load offset |
| 3 | `00` | `AL` |
| 4 | `00` | `AH` |
| 5 | `00` | `BL` |
| 6 | `00` | `BH` |
| 7 | `00` | `CL` |
| 8 | `00` | `CH` |
| 9 | `00` | `DL` |
| 10 | `00` | `DH` |
| 11 | `0100` | `DS` |
| 12 | `0100` | `ES` |
| 13 | `0000` | `SI` |
| 14 | `0000` | `DI` |
| 15 | `0000` | `BP` |
| 16 | `0100` | `CS` |
| 17 | `0000` | `IP` |
| 18 | `0100` | `SS` |
| 19 | `FFFE` | `SP` |
| 48 | `MEM=0100:FFFE,00FF-0100:FF00,F4` | Pre-load memory patches |

**Critical `.COM` `RET` Exit Mechanism:** Line 48 writes `00 FF` (little-endian `FF00h`) at `0100:FFFE` (top of stack `SS:SP`) and `F4` (`HLT`) at `0100:FF00`. Thus a `.COM` program loaded at `0100:0100` (with `ORG 100h`) that ends with `RET` pops `FF00h` into `IP` and executes `HLT` (`F4h`) cleanly!
(Syntax for `#MEM=...#`: `#MEM=<addr>,<hex_bytes>-<addr>,<hex_bytes>#`, spaces in byte strings ignored, `addr` is `nnnnn` physical or `nnnn:nnnn` logical.)

### 3.3 `emu8086.ini` Key Runtime Defaults

- `EMUPORT=c:\emu8086.io` (65,536-byte I/O port backing file)
- `HARDWARE_INTERRUPTS=true` (initial CPU `IF = 1`)
- `HW_INTERRUPT_FILE=c:\emu8086.hw` (256-byte hardware IRQ trigger file)
- `VDRIVE_PATH=default` (`<install_dir>\vdrive\`)
- `START_OUTSIDE_DEVICES_FOLDER=false` (restricts `#start=...#` to `DEVICES\`)
- `BEEP=true` (ASCII 7 bell & keyboard buffer overflow beep)
- `SCREEN_HOTKEYS=true` (F6/F8 etc. intercepted by screen window instead of keyboard buffer)
- `STRICT_SYNTAX=true`, `TRIM_ORIGINAL_SOURCE=true`, `ENABLE_STEP_BACK=true`, `LISTING=true`, `ACTIVATE_SCREEN=true`, `ACTIVATE_SCREEN_WHEN_STOPPED=true`, `ALWAYS_BACKUP=true`
- Optional hidden flag checked by `modAlwaysOnTop.bas`: `devices_on_top=true`

---

## 4. Virtual Devices IPC & State Machines (`DEVICES/DEVELOPER/sources/`)

### 4.1 Transport Protocol (`io.bas` & `emu8086.hw`)

- **I/O Port File (`c:\emu8086.io`):** Random-access shared file where CPU port `P` (`0..65535`) maps directly to 0-based byte offset `P` (1-based `P + 1` in VB6 `Open ... For Random Shared As fNum Len = 1`).
  - `READ_IO_BYTE(P)` -> unsigned byte at offset `P`.
  - `WRITE_IO_BYTE(P, v)` -> writes byte `v` at offset `P`.
  - `READ_IO_WORD(P)` -> little-endian `(byte[P+1] << 8) | byte[P]`, converted to signed 16-bit (`-32768..32767`: if `u > 32767` then `u - 65536`).
  - `WRITE_IO_WORD(P, v)` -> writes `v & 0xFF` to `P`, `(v & 0xFF00) >> 8` to `P + 1`.
- **Hardware Interrupts (`c:\emu8086.hw`):** 256-byte file. When CPU `IF == 1`, the emulator polls bytes `0..255`. Any non-zero byte at offset `vec` triggers `INT vec` via the IVT (`0000:vec*4`) and the emulator **immediately resets byte `vec` in `emu8086.hw` to `00h`**. (`Hardware_Interrupt_Example.zip`: `frmInterrupt.frm` writes `0xFF` to offset `0x90`, and also writes `0xFF` to port `111` every `100 ms`).
- **Device Auto-Activation:** `#start=<exe_name>#` directive, or scanning comments/string buffers for `<device>.exe` in `DEVICES\`.

---

### 4.2 `Traffic_Lights.exe` (`frmTrafficLights.frm`) — Ports `4..5` (16-bit Word)

- **Poll Rate:** `timerUpdate.Interval = 111 ms` (reads byte `4` as `L`, byte `5` as `H`; triggers `update_DEVICE` only on change).
- **Car Physics Timer:** `timerCars.Interval = 50 ms`.
- **Bit Mapping (`bits 0..11`, bits `12..15` unused):** When bit = `1`, lamp is ON (`vbRed`/`vbYellow`/`vbGreen`); when `0`, lamp is OFF (`RGB(127,127,127)`). Circle radius = `4 px` on `picTL` (`218 x 194 px`).

| Bit | Mask | Lane | Color | Circle `(X, Y)` | Car Stop Rule (`timerCars`) |
|---|---|---|---|---|---|
| `0` | `0001h` | `B_T` (Bottom->Top) | Red | `(145, 134)` | — |
| `1` | `0002h` | `B_T` | Yellow | `(145, 146)` | — |
| `2` | `0004h` | `B_T` | Green | `(145, 158)` | `bSTOP_B_T = (bit2 == 0)`; stops if `Top in [134, 140]` |
| `3` | `0008h` | `R_L` (Right->Left) | Red | `(159, 58)` | — |
| `4` | `0010h` | `R_L` | Yellow | `(170, 58)` | — |
| `5` | `0020h` | `R_L` | Green | `(182, 58)` | `bSTOP_R_L = (bit5 == 0)`; stops if `Left in [159, 165]` |
| `6` | `0040h` | `T_B` (Top->Bottom) | Red | `(78, 43)` | — |
| `7` | `0080h` | `T_B` | Yellow | `(78, 32)` | — |
| `8` | `0100h` | `T_B` | Green | `(78, 20)` | `bSTOP_T_B = (bit8 == 0)`; stops if `(Top+Height) in [37, 43]` |
| `9` | `0200h` | `L_R` (Left->Right) | Red | `(64, 120)` | — |
| `10` | `0400h` | `L_R` | Yellow | `(52, 120)` | — |
| `11` | `0800h` | `L_R` | Green | `(40, 120)` | `bSTOP_L_R = (bit11 == 0)`; stops if `(Left+Width) in [58, 64]` |

Car speed when moving: `5 px` per `50 ms` tick, wrapping off-screen with `10 px` margin.

---

### 4.3 `Stepper_motor.exe` (`frmStepperMotor.frm`) — Port `7` (1 Byte, Bidirectional)

- **Poll Rate:** `timerUpdater.Interval = 107 ms`.
- **Handshake:**
  1. On `Form_Load`: calls `update_DEVICE` (`uSTATUS_REGISTER` starts `0`, sets bit 7 -> writes `80h` to port `7`; `uSTATUS_REGISTER_PREV` starts `0`).
  2. Whenever `READ_IO_BYTE(7) <> uSTATUS_REGISTER_PREV`: displays `"busy"` (blue), updates rotor + dot using `uTEMP = uSTATUS_REGISTER And 7`, then sets **bit 7 (`Or 128` / `80h`)** and writes `uSTATUS_REGISTER` back to port `7`, sets `"ready"` (red), and sets `uSTATUS_REGISTER_PREV = uSTATUS_REGISTER` (the bit-7-set value).
  3. **Quirk:** Change detection triggers even if CPU writes bit 7 = `1`, provided the full byte differs from `uSTATUS_REGISTER_PREV`. Writing the exact same byte (including bit 7 = `1`) does not re-trigger.
- **Magnets Visual (`picTL` `88 x 128 px`):** Bit 0 = right magnet `(x+25, 93)`, Bit 1 = center magnet `(x, 100)`, Bit 2 = left magnet `(x-25, 93)` (`10x10` rect, red if `1`, blue if `0`). Direction text at `(0,0)`: `"->"` if `iMOVES > 0`, `"<-"` if `iMOVES < 0`, `"-"` if `0`.

#### Exact 4-State Rotor Transition Table (`(uTEMP, iCUR) -> (iNEW, iMOVES)`)

Initial state: `iCUR = 0`, `uCURRENT_DOT_POS = 0`.  
`iMOVES`: `+1` = `dLEFT` (CW half-step), `-1` = `dRIGHT` (CCW half-step), `+2` = `dLEFT_FS` (CW full-step), `-2` = `dRIGHT_FS` (CCW full-step), `0` = stay.

| `uTEMP` (`port7 & 7`) | `iCUR = 0` | `iCUR = 1` | `iCUR = 2` | `iCUR = 3` |
|---|---|---|---|---|
| `0` (`000b`) | `(0, 0)` | `(1, 0)` | `(2, 0)` | `(3, 0)` |
| `1` (`001b`) | `(1, +2)` | `(1, 0)` | `(1, +1)` | `(1, -1)` |
| `2` (`010b`) | `(0, 0)` | `(1, 0)` | `(0, -1)` | `(0, +1)` |
| `3` (`011b`) | `(3, -1)` | `(3, +1)` | `(3, -2)` | `(3, 0)` |
| `4` (`100b`) | `(1, -2)` | `(1, 0)` | `(1, +1)` | `(1, -1)` |
| `5` (`101b`) | `(0, 0)` | `(1, 0)` | `(1, +1)` | `(1, -1)` |
| `6` (`110b`) | `(2, +1)` | `(2, -1)` | `(2, 0)` | `(2, +2)` |
| `7` (`111b`) | `(0, 0)` | `(1, 0)` | `(0, -1)` | `(0, +1)` |

*(Note: Notice `Case 5` (`101b`) `iCUR=0` stays at `0`, and `Case 2`/`Case 7` `iCUR=1` stays at `1` in code.)*

#### Exact 32-Position Indicator Dot Table (`uCURRENT_DOT_POS`)

Dot index wraps modulo 32:
`pos = (pos + iMOVES) mod 32` (specifically: if `pos == 0` and `iStep < 0`, `pos = 32`; `pos += iStep`; `-1 -> 31`, `32 -> 0`, `33 -> 1`).  
Drawn as a `DrawWidth = 2` green line from `(iX, iY)` to center `(43, 43)`:

| Pos | `(X, Y)` | Pos | `(X, Y)` | Pos | `(X, Y)` | Pos | `(X, Y)` |
|---|---|---|---|---|---|---|---|
| `0` | `(43, 86)` | `8` | `(1, 44)` | `16` | `(42, 2)` | `24` | `(85, 43)` |
| `1` | `(34, 85)` | `9` | `(2, 36)` | `17` | `(50, 2)` | `25` | `(84, 51)` |
| `2` | `(26, 83)` | `10` | `(3, 27)` | `18` | `(58, 5)` | `26` | `(81, 60)` |
| `3` | `(20, 78)` | `11` | `(7, 20)` | `19` | `(65, 9)` | `27` | `(77, 67)` |
| `4` | `(14, 74)` | `12` | `(13, 14)` | `20` | `(71, 14)` | `28` | `(73, 73)` |
| `5` | `(8, 67)` | `13` | `(19, 9)` | `21` | `(77, 20)` | `29` | `(66, 78)` |
| `6` | `(4, 59)` | `14` | `(26, 5)` | `22` | `(81, 27)` | `30` | `(58, 82)` |
| `7` | `(2, 52)` | `15` | `(34, 2)` | `23` | `(84, 35)` | `31` | `(51, 85)` |

---

### 4.4 `Robot.exe` (`frmRobot.frm`) — Ports `9, 10, 11` (3 Bytes)

- **Grid:** `9 x 6` cells (`X in 0..8`, `Y in 0..5`), `32 x 32 px` per cell (`288 x 192 px` canvas).
- **Map Cell IDs (`theMAP(0..8, 0..5)`):**
  - `0` (`00h`): `ID_EMPTY`
  - `1` (`01h`): `ID_ROBOT_0` (facing East / Right, `+X`, `0°`)
  - `2` (`02h`): `ID_ROBOT_90` (facing North / Up, `-Y`, `90°`)
  - `3` (`03h`): `ID_ROBOT_180` (facing West / Left, `-X`, `180°`)
  - `4` (`04h`): `ID_ROBOT_270` (facing South / Down, `+Y`, `270°`)
  - `7` (`07h`): `ID_WALL`
  - `10` (`0Ah`): `ID_LAMP_ON`
  - `11` (`0Bh`): `ID_LAMP_OFF`

- **Ports & Poll Rate:**
  - **Port `9` (Command, input):** Polled every `117 ms` (`timerPortReader`). Triggers `setCOMMAND(byteT)` **only when `byteT <> uCOMMAND_REGISTER`**.
    - `0`: Do nothing
    - `1`: Move forward 1 cell in `iROBOT_DIRECTION` (`0->X+1, 90->Y-1, 180->X-1, 270->Y+1`). Fails with error bit 2 if out of bounds (`X<0`, `X>8`, `Y<0`, `Y>5`) or target cell `theMAP(tX,tY) <> 0`. On valid move, updates `theMAP` immediately and animates `32 px` at `1 px / 1 ms` (`timer_Do_ROBOT_MOVE.Interval = 1`), keeping `busy = 1` until animation finishes.
    - `2`: Turn left (`+90°` CCW, animated as `+45°` immediately and `+45°` after `250 ms` via `timer_COMPLETE_LEFT`). Updates `theMAP` to the final `+90°` `ID_ROBOT_*` immediately (2004-09-23 bug fix).
    - `3`: Turn right (`-90°` CW, animated as `-45°` immediately and `-45°` after `250 ms` via `timer_COMPLETE_RIGHT`). Updates `theMAP` to the final `-90°` `ID_ROBOT_*` immediately.
    - `4`: Examine cell in front (instantaneous, `busy` cleared on return). Out-of-bounds returns `ID_WALL` (`255`). Writes to **Port `10`** and sets **Status bit 0**:
      - `ID_EMPTY (0)` -> `0`
      - `ID_WALL (7)` or out-of-bounds -> `255` (`FFh`)
      - `ID_LAMP_ON (10)` -> `7`
      - `ID_LAMP_OFF (11)` -> `8`
    - `5`: Switch ON lamp in front (instantaneous). Succeeds only if front cell is `ID_LAMP_OFF`; sets error bit 2 if `ID_LAMP_ON` or not a lamp.
    - `6`: Switch OFF lamp in front (instantaneous). Succeeds only if front cell is `ID_LAMP_ON`; sets error bit 2 if `ID_LAMP_OFF` or not a lamp.
    - Any other value: sets error bit 2.
  - **Port `10` (Data, output):** Result of last `examine` (`4`).
  - **Port `11` (Status, output):** Written whenever status updates:
    - **Bit 0 (`01h`):** `1` = new data ready in port 10 (set by `examine`). **Edge case:** `set_STATUS_DATA_OLD` is commented out in VB6 source, so bit 0 stays `1` forever after the first `examine`!
    - **Bit 1 (`02h`):** `1` = busy executing move/turn; `0` = ready. If a command arrives while `bROBOT_BUSY = True`, it is rejected and error bit 2 is set.
    - **Bit 2 (`04h`):** `1` = last command failed / invalid / rejected while busy; `0` = success (cleared at start of every accepted `do_ROBOT_COMMAND`).

- **Critical Port 9 Edge Case:** `uCOMMAND_REGISTER` is **NOT** cleared to `0` after execution and `frmRobot` never writes `0` back to port `9`. Consequently, writing the *same* command byte twice consecutively (e.g. `OUT 9, 1` then `OUT 9, 1`) will NOT be detected by `timerPortReader` (`uCOMMAND_REGISTER <> byteT` is False) unless `0` or another command byte is written in between!

- **54-Byte `robot_map.dat` Serialization:** Stored row-major (`for y = 0 to 5: for x = 0 to 8`, 54 bytes). Saved on window close (`Form_Unload`).
  - **Shipped source map (`DEVICES/DEVELOPER/sources/robot_map.dat`, untouched 2005-10-17):**
    ```text
    y=0: 00 00 00 00 00 00 00 0B 00
    y=1: 00 0B 00 00 07 00 00 00 07
    y=2: 0B 00 00 02 00 00 00 00 00
    y=3: 00 00 00 00 00 00 00 00 00
    y=4: 00 00 07 00 00 00 00 0B 00
    y=5: 00 00 00 00 00 00 00 00 00
    ```
    (Robot facing North at `(3,2)`, lamps OFF at `(7,0), (1,1), (0,2), (7,4)`, walls at `(4,1), (8,1), (2,4)`.)
  - **`make_Default_MAP()` fallback (if `robot_map.dat` missing):** Identical except `ID_ROBOT_90 (02)` is at `(3,3)` instead of `(3,2)`:
    `00 00 00 00 00 00 00 0b 00 00 0b 00 00 07 00 00 00 07 0b 00 00 00 00 00 00 00 00 00 00 00 02 00 00 00 00 00 00 00 07 00 00 00 00 0b 00 00 00 00 00 00 00 00 00 00`
  - **Note on `DEVICES/robot_map.dat`:** In this Bottles install it reflects a post-run state (`04` at `(0,1)`, `0A` at `(1,1)`).

---

### 4.5 `Thermometer.exe` (`frmThermometer.frm`) — Ports `125` (out) & `127` (in)

- **Valid Temperature Range:** `[-65, +120]` °C (updates outside `[-65, 120]` are ignored/clamped).
- **Startup State:** `isFlame = True` (heater ON), `txtAirTemperature = "0"`, `iTemperature = 0`.
- **Port `125` (Read by CPU, written by device):** Signed 8-bit two's complement (`if T >= 0 then T else 256 + T`; e.g., `-65 -> 0xBF`, `-1 -> 0xFF`, `120 -> 0x78`). Updated whenever `Set_Temperature` changes `iTemperature`.
- **Port `127` (Written by CPU, polled by device):**
  - Polled every `20 ms` (`TimerPort127Check.Interval = 20`).
  - Bit 0 (`m And 1`): `1` -> heater ON (`SetFlame True`), `0` -> heater OFF (`SetFlame False`). Clicking UI `On/Off` button writes `1` or `0` to port `127`.
- **Heating / Cooling Rate (`TimerTime`):**
  - **Flame ON (`isFlame = True`):** `Interval = 200 ms` -> `+1 °C` per `200 ms` (`5 °C/s`), up to `120 °C` (ignores `txtAirTemperature`).
  - **Flame OFF (`isFlame = False`):** `Interval = 1000 ms` -> moves `±1 °C` per `1000 ms` (`1 °C/s`) toward `Val(txtAirTemperature.Text)` (`-1` if above air temp, `+1` if below air temp).
- **Visual Column & Flame:**
  - `TimerAnimation.Interval = 500 ms` toggles `imgFire.Visible` while `isFlame = True`.
  - Mercury column height `0..315 px` via 316-entry table `a[i] = -65 + i * 0.587` (first `i` where `a[i] >= iTemp`), `Column.Top = 81 + (315 - i)`, `Column.Height = i`.

---

### 4.6 `LED_Display.exe` (`frmLed.frm`) — Ports `199..200` (16-bit Signed Word)

- **Poll Rate:** `Timer1.Interval = 300 ms`.
- **Protocol:** Calls `READ_IO_WORD(199)` (reads byte `199` as low byte, byte `200` as high byte, converts to signed 16-bit integer `-32768..32767`).
- **Rendering:**
  - If `< 0`: shows `imgMINUS`, takes `Abs(lResult)`.
  - Extracts 5 decimal digits (`i = 0..4` from LSD to MSD via `Mod 10` and `Int(/ 10)`), displaying leading zeros (`00000` for `0`, `-32768` for `8000h`).

---

### 4.7 `Printer.exe` (`frmPrinter.frm`) — Port `130` (1 Byte, Handshaked)

- **Poll Rate:** `Timer1.Interval = 200 ms`.
- **Protocol:** Reads `byteChar = READ_IO_BYTE(130)`. If `byteChar <> 0`:
  1. Processes `byteChar` in `printer_print`.
  2. Immediately writes `0` back to port `130` (`WRITE_IO_BYTE 130, 0`) to signal ready for next byte.
- **Line Wrap Check (before printing):** If `picPaper.CurrentX >= picPaper.ScaleWidth`, outputs LF (`10`) and resets `CurrentX = 0`.
- **Exact Control Codes in `frmPrinter.frm`** *(note: differs from `DEVICES/Printer.txt`, which describes an older draft with `08` BS / `10` LF)*:
  - `7` (`BEL`): Calls Win32 `Beep 300, 20` (300 Hz, 20 ms).
  - `9` (`TAB`): Outputs `4` newlines (`For i = 1 To 4: head_print 10: Next i`).
  - `12` (`FF`): Calls `new_page` (`picPaper.Cls`, resets cursor to top-left).
  - `13` (`CR`): Sets `picPaper.CurrentX = 0` (no line feed).
  - `Else` (including `10` LF and all printable/other bytes): Calls `picPaper.Print Chr(byteChar);`.

---

### 4.8 `Simple.exe` (`frmSimple.frm`) — Ports `110` (Byte) & `112..113` (Word)

- **Poll Rate:** `Timer1.Interval = 100 ms`.
- **Reads:** Displays `Hex(READ_IO_BYTE(110)) & "h"` and `Hex(READ_IO_WORD(112)) & "h"` (signed word).
- **Writes:** Typing into `txtOUT_B110` or `txtOUT_W112` (supports decimal, `...h`, `0x...`) immediately calls `WRITE_IO_BYTE 110, tb` or `WRITE_IO_WORD 112, ti`.

---

### 4.9 `VGA_STATE.exe` (`frmVGA_STATE.frm`) — Port `986` (`03DAh`)

- **Poll Rate:** `Timer1.Interval = 1000 ms`.
- **Behavior:** Alternates writing `255` (`FFh`) and `0` (`00h`) to port `986` (`03DAh`, VGA Input Status #1 vertical retrace bit `08h`) so polling loops (`in al, dx / test al, 8`) make forward progress.

---

## 5. `inc/emu8086.inc` and Startup Templates (`inc/`)

### 5.1 `inc/emu8086.inc` Macros & Exact Quirks

All `DEFINE_*` procedure macros insert `JMP skip_proc_<name>` before the `PROC NEAR` so defining them at the top of code (after `ORG 100h`) is safe.

| Macro / Proc | Input / Output | Preserved Regs | Exact Quirks & Parity Requirements |
|---|---|---|---|
| `PUTC char` | `char` (imm/reg8/mem8) | `AX` | Calls `INT 10h / AH=0Eh`. Does **not** set `BH` (page) or `BL` (color). Note `PRINT_NUM_UNS` invokes `PUTC AL` -> `MOV AL, AL`. |
| `PRINT sdat` | string literal/bytes | `AX, SI` | Embeds `s_dcl DB sdat, 0` inline, `LEA SI, s_dcl`, reads `CS:[SI]`. Works regardless of `DS`, assumes `CS` offset matches assembler. No newline. |
| `PRINTN sdat` | string literal/bytes | `AX, SI` | Same as `PRINT`, appends `13, 10, 0`. |
| `CURSOROFF` | — | `AX, CX` | `INT 10h / AH=01h, CH=28h, CL=09h` (bit 5 disables cursor). |
| `CURSORON` | — | `AX, CX` | `INT 10h / AH=01h, CH=08h, CL=09h`. |
| `GOTOXY col, row` | `col -> DL, row -> DH` | `AX, BX, DX` | Sets `BH=0`, calls `INT 10h / AH=02h`. |
| `DEFINE_SCAN_NUM` -> `SCAN_NUM` | Reads keyboard into **`CX`** (signed 16-bit) | `DX, AX, SI` (`CX` = out) | **1) CS-relative vars:** `make_minus DB ?`, `ten DW 10` live inside CS; writes `CS:make_minus`. Requires writable CS. **2) Sign quirk:** `-` anywhere (even mid-number) sets `make_minus=1`; backspace does not clear it. **3) Range quirk:** Accumulates unsigned 16-bit (`0..65535`) via `MUL CS:ten` (`DX!=0` check) and `ADD CX, AX` (`JC`), then `NEG CX` at end (`65535` accepted, `-65535` wraps). **4) Echo-then-erase:** Echoes every key via `INT 10h/0Eh` *before* validating, then erases invalid chars / backspace with `8, ' ', 8`. |
| `DEFINE_PRINT_STRING` -> `PRINT_STRING` | `DS:SI` -> NUL-term string | `AX, SI` | Reads `[SI]` (DS-relative, unlike `PRINT`). |
| `DEFINE_PTHIS` -> `PTHIS` | Inline NUL-term string after `CALL PTHIS` | `AX, SI` | Pops `IP` from `[SP]`, prints `CS:[SI]` until `0`, pushes updated `SI` back to `[SP]`. **Quirk:** Saves/restores `SI` in `CS:temp1 DW ?` (non-reentrant, requires writable CS, `NEAR` call only). |
| `DEFINE_GET_STRING` -> `GET_STRING` | `DS:DI` = buffer, `DX` = max size (incl. NUL) | `AX, CX, DI, DX` | If `DX <= 1`, returns immediately **without** writing NUL at `[DI]`. Otherwise reserves 1 byte (`DEC DX`), handles `BS (8)` with `JCXZ`, stops on `CR (13)` and writes `[DI]=0`. |
| `DEFINE_CLEAR_SCREEN` -> `CLEAR_SCREEN` | — | `AX, DS, BX, CX, DI` | **Quirk: Clobbers `DX`!** Pushes/pops `AX, DS, BX, CX, DI` but omits `DX`, leaving `DX = 0000h` from `INT 10h/02h`. Reads screen dimensions from BDA `0040:0084` (`DH`, rows-1) and `0040:004A` (`DL`, `DEC DL`), scrolls via `INT 10h/06h, AL=0, BH=07, CX=0`, homes cursor on page 0. |
| `DEFINE_PRINT_NUM` -> `PRINT_NUM` | `AX` (signed 16-bit) | `DX, AX` | **Dependency:** Calls `PRINT_NUM_UNS`; requires `DEFINE_PRINT_NUM_UNS`. Prints `'-'` and `NEG AX` if negative (`-32768` / `8000h` works cleanly). |
| `DEFINE_PRINT_NUM_UNS` -> `PRINT_NUM_UNS` | `AX` (unsigned 16-bit) | `AX, BX, CX, DX` | Divides `BX` (init `10000`) by `CS:ten` (`10`) in a loop; skips leading zeros via `CX` flag; special-cases `AX=0`. |

### 5.2 Startup Templates (`inc/*_template.txt`)

- **emu8086 Native Assembler Templates:**
  - `0_com_template.txt`: `org 100h` ... `ret` (relies on `default.binf` `SP=FFFEh`, `[0100:FFFE]=FF00h`, `[0100:FF00]=F4h` `HLT`).
  - `1_exe_template.txt`: Multi-segment `data segment ... ends`, `stack segment dw 128 dup(0) ends`, `code segment start: mov ax, data / mov ds, ax / mov es, ax ... mov ax, 4c00h / int 21h ends`, `end start`.
  - `2_bin_template.txt`: `#make_bin#` with explicit `#LOAD_SEGMENT=0500h#`, `#LOAD_OFFSET=0000h#`, `#CS=0500h#`, `#IP=0000h#`, `#DS=0500h#`, `#ES=0500h#`, `#SS=0500h#`, `#SP=FFFEh#`, `#AX..#BP=0000h#`, ending with `HLT`. Directives are saved to `<name>.binf`.
  - `3_boot_template.txt`: `#make_boot#`, `org 7c00h`, `.binf` defaults to load/CS:IP at `0000:7C00`, ending with `INT 19h`.
- **FASM Templates (`#fasm#`):**
  - `fasm_0_com_template.txt`: `#fasm#`, `name "mycode"`, `org 100h`, demo code + `ret`.
  - `fasm_1_exe_template.txt`: `#fasm#`, `format MZ`, `entry code_seg:start`, `stack 256`, `segment data_seg`, `segment code_seg`, `int 21h` (`4C00h`).
  - `fasm_2_bin_template.txt`: `#fasm#`, `#make_bin#`, same `#LOAD_SEGMENT=0500h#` / `#CS=0500h#` / `#SP=FFFEh#` directives, `HLT`.
  - `fasm_3_boot_template.txt`: `#fasm#`, `#make_boot#`, `org 7c00h`, `INT 19h`.

---

## 6. `vdrive/` Structure and `FLOPPY_0`

### 6.1 `vdrive/` Directory Structure

`c:\emu8086\vdrive\` contains 7 empty subdirectories by default:
`A\`, `B\`, `C\`, `D\`, `E\`, `F\`, `tmp\`.  
No pre-populated files exist under `vdrive/`.

### 6.2 `FLOPPY_0` (1,474,560 bytes / 1.44 MB = 2,880 sectors x 512 bytes)

- **Boot Sector (Sector 0, `0x000000..0x0001FF`):** **All `0x00`** (512 zero bytes; no MBR, no BPB, no `55 AA` boot signature).
- **Non-Zero Bytes in Entire `FLOPPY_0`:** Only **282 non-zero bytes** exist across the whole 1.44 MB image (likely build-time buffer artifacts rather than filesystem metadata):
  1. **Sector 15 (`0x001EDC..0x001EEF`, 20 bytes):** `90` (`NOP`) repeated 20 times.
  2. **Sector 2863 (`0x165E00..0x165FFF`, 256 non-zero bytes) & Sector 2864 (`0x166000..0x166085`, 6 non-zero bytes):**
     - `0x165E00..0x166000`: Byte-shifted `F4 00 01 00` pattern (`00 01 00 F4` = `F400:0100` IVT entries shifted by 1 byte, ending with `F4` at `0x166000`).
     - `0x166011`: `21`, `0x166014..0x166015`: `80 02` (`0280h` = 640 KB), `0x16604B`: `28` (40 cols), `0x166085`: `18` (24 = 25 rows - 1).
  - All remaining 1,474,278 bytes are `0x00`.
