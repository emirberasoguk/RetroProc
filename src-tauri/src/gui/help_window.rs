//! Native Win95 Help & 8086 Reference Browser (Zero WebKit, Pure GTK3 + Cairo)
//! Built-in searchable reference aligned with original emu8086 v4.08 documentation:
//! - 8086 Instruction Set
//! - BIOS & DOS Interrupts (INT 10h, 16h, 21h, 13h, 17h, 19h, 1Ah, 33h)
//! - 8086 Assembly Tutorials
//! - Directives & File Templates
//! - Memory Map & Virtual Device I/O Ports

use crate::gui::frm_main::{load_active_tab_into_view, lsp_notify_open};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use std::cell::RefCell;

use crate::gui::help_tr::HELP_TOPICS_TR;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HelpCategory {
    All,
    Instructions,
    Interrupts,
    Tutorials,
    Directives,
    MemoryIo,
}

impl HelpCategory {
    pub fn tag(self) -> &'static str {
        match self {
            HelpCategory::All => "ALL",
            HelpCategory::Instructions => "INST",
            HelpCategory::Interrupts => "INT",
            HelpCategory::Tutorials => "TUT",
            HelpCategory::Directives => "DIR",
            HelpCategory::MemoryIo => "MEM",
        }
    }
}

pub struct HelpTopic {
    pub title: &'static str,
    pub category: HelpCategory,
    pub keywords: &'static str,
    pub body: &'static str,
    pub example: Option<&'static str>,
}

pub const HELP_TOPICS: &[HelpTopic] = &[
    // ==================== TUTORIALS ====================
    HelpTopic {
        title: "1. Getting Started & 8086 Registers",
        category: HelpCategory::Tutorials,
        keywords: "tutorial registers ax bx cx dx si di bp sp cs ds es ss ip flags",
        body: "\
# 8086 CPU Architecture & Registers

The Intel 8086 is a 16-bit microprocessor with a 20-bit address bus (1 MB RAM).

## General Purpose Registers (16-bit / 8-bit)
  AX (AH:AL) - Accumulator (arithmetic, I/O, MUL/DIV)
  BX (BH:BL) - Base register (memory addressing [BX])
  CX (CH:CL) - Counter (LOOP, REP, shifts with CL)
  DX (DH:DL) - Data (port address in DX, 32-bit MUL/DIV)

## Pointer & Index Registers
  SI - Source Index       DI - Destination Index
  BP - Base Pointer       SP - Stack Pointer
  IP - Instruction Pointer (paired with CS as CS:IP)

## Segment Registers
  CS - Code Segment       DS - Data Segment
  SS - Stack Segment      ES - Extra Segment

Physical Address = (Segment * 16) + Offset  (e.g. 0700:0100 -> 07100h)

## Quick Workflow in emu8086
  1. Write code or click New to pick COM / EXE / BIN / BOOT template.
  2. Click Emulate (or Compile) to assemble and open the emulator.
  3. Use Step, Step Back, Run, or click a line to toggle a red breakpoint.",
        example: Some("org 100h\n\nmov ax, 1234h\nmov bx, 0056h\nadd ax, bx\n\nmov ah, 4Ch\nint 21h\n"),
    },
    HelpTopic {
        title: "2. Memory Addressing Modes",
        category: HelpCategory::Tutorials,
        keywords: "tutorial addressing mode brackets bx bp si di offset lea ptr",
        body: "\
# 8086 Memory Addressing Modes

Only four registers may appear inside memory brackets [ ... ]:
  Base registers:  BX, BP
  Index registers: SI, DI

## Valid Combinations
  [BX], [BP], [SI], [DI]
  [BX + SI], [BX + DI], [BP + SI], [BP + DI]
  Any of the above + 8-bit or 16-bit signed displacement: [BX + 4], [SI + var]

## Default Segments
  [BP + ...] uses SS (Stack Segment) by default.
  All other memory operands use DS (Data Segment) by default.
  Override explicitly with ES:[DI], CS:[BX], SS:[SI], DS:[BP].

## Size Overrides
  When neither operand is a register, specify BYTE PTR or WORD PTR:
  mov byte ptr [bx], 41h
  mov word ptr [si], 1234h",
        example: Some("org 100h\n\nmov bx, offset table\nmov al, [bx]\nmov ah, [bx+1]\nmov byte ptr [bx+2], 99h\nhlt\n\ntable db 11h, 22h, 00h\n"),
    },
    HelpTopic {
        title: "3. Variables, Arrays & DUP",
        category: HelpCategory::Tutorials,
        keywords: "tutorial variables arrays db dw dd dup offset",
        body: "\
# Defining Data in 8086 Assembly

## Data Directives
  DB - Define Byte (8-bit, 0..255 or -128..127, or ASCII string)
  DW - Define Word (16-bit, little-endian: low byte at lower address)
  DD - Define Double Word (32-bit)

## Arrays & DUP
  arr   db 10, 20, 30, 40
  buf   db 32 dup(0)         ; 32 zero bytes
  msg   db 'Hello!', 0Dh, 0Ah, '$'
  words dw 1000h, 2000h

## Getting Address vs Value
  mov al, var        ; loads VALUE stored at var
  mov bx, offset var ; loads 16-bit OFFSET address of var
  lea bx, var        ; same as offset var, also works for [bx+si+4]",
        example: Some("org 100h\n\nmov cx, 4\nmov si, offset nums\nmov ax, 0\nsum_loop:\n    add al, [si]\n    inc si\n    loop sum_loop\nhlt\n\nnums db 10, 20, 30, 40\n"),
    },
    HelpTopic {
        title: "4. Stack, Procedures & Recursion",
        category: HelpCategory::Tutorials,
        keywords: "tutorial stack push pop call ret proc endp sp bp",
        body: "\
# The 8086 Stack & Procedures

The stack lives in SS:SP and grows DOWNWARD (toward lower addresses).
  PUSH src  ->  SP = SP - 2;  [SS:SP] = src
  POP  dst  ->  dst = [SS:SP];  SP = SP + 2

## Procedures
  CALL label  -> pushes return IP onto stack, jumps to label
  RET         -> pops IP from stack and resumes after CALL
  RET n       -> pops IP and adds n to SP (cleans stack arguments)

## Tip
  Open Quick View -> Stack in the emulator to watch SP (navy row) and
  BP (blue row) update live on every PUSH, POP, CALL, and RET.",
        example: Some("org 100h\n\nmov ax, 5\ncall double_ax\nhlt\n\ndouble_ax proc\n    push bx\n    mov bx, ax\n    add ax, bx\n    pop bx\n    ret\ndouble_ax endp\n"),
    },
    HelpTopic {
        title: "5. Numbering Systems & Flags",
        category: HelpCategory::Tutorials,
        keywords: "tutorial binary hex decimal octal signed unsigned flags cf zf sf of pf af",
        body: "\
# Numbering Systems & CPU Flags

## Literal Formats in emu8086
  Decimal:  123, -45, 100d
  Hex:      0FFh, 1234h, 0x1A  (hex starting with A-F must begin with 0)
  Binary:   10110010b, 0b1010
  Octal:    377o, 377q
  ASCII:    'A' (41h = 65)

## Status Flags (FLAGS register)
  CF (Carry)      - Unsigned overflow/borrow out of MSB
  ZF (Zero)       - Result is 0
  SF (Sign)       - MSB of result (1 = negative in two's complement)
  OF (Overflow)   - Signed arithmetic overflow
  PF (Parity)     - 1 if low byte has an even number of 1-bits
  AF (Aux Carry)  - Carry from bit 3 to bit 4 (used by DAA/DAS)
  DF (Direction)  - 0 = increment SI/DI (CLD), 1 = decrement (STD)
  IF (Interrupt)  - 1 = hardware interrupts enabled (STI/CLI)",
        example: None,
    },

    // ==================== INSTRUCTIONS ====================
    HelpTopic {
        title: "MOV / XCHG / LEA - Data Transfer",
        category: HelpCategory::Instructions,
        keywords: "mov xchg lea data transfer copy swap address",
        body: "\
# Data Transfer Instructions

## MOV dst, src
  Copies src to dst. Flags affected: NONE.
  Valid: reg<-reg, reg<-mem, mem<-reg, reg<-imm, mem<-imm, seg<-reg16/mem16.
  Invalid: mem<-mem, seg<-imm, CS as destination.

## XCHG op1, op2
  Exchanges values of op1 and op2 (reg/reg or reg/mem). Flags: NONE.

## LEA reg16, mem
  Loads the 16-bit effective address (offset) of mem into reg16.
  Flags: NONE. Example: lea dx, msg",
        example: Some("org 100h\nmov ax, 1111h\nmov bx, 2222h\nxchg ax, bx\nlea dx, msg\nhlt\nmsg db 'OK$'\n"),
    },
    HelpTopic {
        title: "ADD / ADC / SUB / SBB / INC / DEC / NEG",
        category: HelpCategory::Instructions,
        keywords: "add adc sub sbb inc dec neg arithmetic carry borrow",
        body: "\
# Basic Arithmetic Instructions

## ADD dst, src   /   ADC dst, src
  ADD: dst = dst + src
  ADC: dst = dst + src + CF (multi-word addition)
  Flags: CF, ZF, SF, OF, PF, AF.

## SUB dst, src   /   SBB dst, src
  SUB: dst = dst - src
  SBB: dst = dst - src - CF (multi-word subtraction)
  Flags: CF, ZF, SF, OF, PF, AF.

## INC dst   /   DEC dst
  Adds/subtracts 1. Note: DOES NOT modify CF!
  Flags: ZF, SF, OF, PF, AF.

## NEG dst
  Two's complement negation: dst = 0 - dst.
  Flags: CF (0 if dst was 0, else 1), ZF, SF, OF, PF, AF.",
        example: Some("org 100h\nmov ax, 0FFFFh\nadd ax, 2      ; AX=0001h, CF=1\nmov bx, 10\nadc bx, 0      ; BX=11 (adds CF)\nneg bx         ; BX=-11 (FFF5h)\nhlt\n"),
    },
    HelpTopic {
        title: "MUL / IMUL / DIV / IDIV - Multiply & Divide",
        category: HelpCategory::Instructions,
        keywords: "mul imul div idiv multiply divide remainder overflow cbw cwd",
        body: "\
# Multiplication & Division

## MUL src (unsigned)  /  IMUL src (signed)
  8-bit  src:  AX    = AL * src
  16-bit src:  DX:AX = AX * src
  Flags: CF and OF set if upper half (AH or DX) is non-zero (MUL)
         or not sign-extension of lower half (IMUL).

## DIV src (unsigned)  /  IDIV src (signed)
  8-bit  src:  AL = AX / src,        AH = AX % src
  16-bit src:  AX = DX:AX / src,     DX = DX:AX % src
  Always clear DX (xor dx, dx) before unsigned 16-bit DIV,
  or use CWD before signed 16-bit IDIV!
  Divide by zero or quotient overflow triggers INT 00h.",
        example: Some("org 100h\nmov ax, 100\nmov bl, 7\ndiv bl         ; AL = 14 (0Eh), AH = 2\n\nmov ax, 1000\nxor dx, dx\nmov cx, 30\ndiv cx         ; AX = 33, DX = 10\nhlt\n"),
    },
    HelpTopic {
        title: "CMP & Conditional Jumps (JE, JNE, JG, JL, JA, JB)",
        category: HelpCategory::Instructions,
        keywords: "cmp jmp je jz jne jnz jg jge jl jle ja jae jb jbe jc jnc js jo branch",
        body: "\
# Comparison & Branching

## CMP op1, op2
  Computes (op1 - op2) and sets flags WITHOUT modifying op1.
  Flags: CF, ZF, SF, OF, PF, AF.

## Equality Jumps
  JE  / JZ   - Jump if Equal (ZF = 1)
  JNE / JNZ  - Jump if Not Equal (ZF = 0)

## Unsigned Comparisons (Above / Below)
  JA  / JNBE - Above (CF=0 and ZF=0)
  JAE / JNB  - Above or Equal (CF=0)
  JB  / JNAE - Below (CF=1)
  JBE / JNA  - Below or Equal (CF=1 or ZF=1)

## Signed Comparisons (Greater / Less)
  JG  / JNLE - Greater (ZF=0 and SF=OF)
  JGE / JNL  - Greater or Equal (SF=OF)
  JL  / JNGE - Less (SF!=OF)
  JLE / JNG  - Less or Equal (ZF=1 or SF!=OF)",
        example: Some("org 100h\nmov ax, 15\ncmp ax, 10\njg is_greater\nmov bx, 0\njmp done\nis_greater:\nmov bx, 1\ndone:\nhlt\n"),
    },
    HelpTopic {
        title: "AND / OR / XOR / NOT / TEST - Bitwise Logic",
        category: HelpCategory::Instructions,
        keywords: "and or xor not test bitwise mask clear toggle",
        body: "\
# Bitwise Logical Instructions

## AND dst, src   - Mask bits (keeps bits where src=1). CF=0, OF=0.
## OR  dst, src   - Set bits (sets bits where src=1). CF=0, OF=0.
## XOR dst, src   - Toggle bits. Common idiom: xor ax, ax (sets AX=0).
## NOT dst        - Invert all bits (one's complement). Flags: NONE.
## TEST op1, op2  - Performs AND and sets ZF/SF/PF without altering op1.

Common Idioms:
  and al, 0Fh     ; isolate low nibble
  or  al, 30h     ; convert digit 0..9 to ASCII '0'..'9'
  test al, 1      ; check if AL is odd (JNZ = odd, JZ = even)",
        example: Some("org 100h\nmov al, 5\nor al, 30h      ; AL = '5' (35h)\nmov ah, 0Eh\nint 10h\nhlt\n"),
    },
    HelpTopic {
        title: "SHL / SHR / SAL / SAR / ROL / ROR / RCL / RCR",
        category: HelpCategory::Instructions,
        keywords: "shl shr sal sar rol ror rcl rcr shift rotate bits cl",
        body: "\
# Shift & Rotate Instructions

Count operand on real 8086 is either 1 or register CL (emu8086 also
allows immediate counts for convenience).

## Shifts
  SHL / SAL dst, cnt - Shift left (multiply by 2^cnt), 0 enters bit 0
  SHR dst, cnt       - Logical shift right (unsigned / 2^cnt), 0 enters MSB
  SAR dst, cnt       - Arithmetic shift right (signed / 2^cnt), preserves sign

## Rotates
  ROL / ROR dst, cnt - Rotate bits around without CF
  RCL / RCR dst, cnt - Rotate through Carry Flag (9-bit or 17-bit ring)",
        example: Some("org 100h\nmov ax, 0003h\nshl ax, 1       ; AX = 6\nmov cl, 2\nshl ax, cl      ; AX = 24\nsar ax, 1       ; AX = 12\nhlt\n"),
    },
    HelpTopic {
        title: "LOOP / LOOPE / LOOPNE / JCXZ",
        category: HelpCategory::Instructions,
        keywords: "loop loope loopz loopne loopnz jcxz cx counter",
        body: "\
# Loop Instructions

## LOOP label
  Decrements CX by 1; if CX != 0, jumps to label. Flags: NONE.
  Warning: If CX starts at 0, LOOP wraps CX to FFFFh (65535 iterations)!
  Guard with JCXZ if CX might be 0.

## LOOPE / LOOPZ label
  CX = CX - 1; jump if CX != 0 AND ZF == 1.

## LOOPNE / LOOPNZ label
  CX = CX - 1; jump if CX != 0 AND ZF == 0.

## JCXZ label
  Jump to label if CX == 0.",
        example: Some("org 100h\nmov cx, 5\nmov ax, 0\nagain:\n    add ax, cx\n    loop again   ; AX = 5+4+3+2+1 = 15\nhlt\n"),
    },
    HelpTopic {
        title: "String Ops: MOVSB / STOSB / LODSB / CMPSB / SCASB + REP",
        category: HelpCategory::Instructions,
        keywords: "rep repe repne movsb movsw lodsb stosb cmpsb scasb cld std string",
        body: "\
# String Instructions (DS:SI -> ES:DI)

Direction Flag controls pointer movement:
  CLD -> DF = 0 (SI and DI increment by 1 for byte, 2 for word)
  STD -> DF = 1 (SI and DI decrement)

## Operations
  MOVSB / MOVSW - Copy [DS:SI] -> [ES:DI]
  LODSB / LODSW - Load [DS:SI] -> AL / AX
  STOSB / STOSW - Store AL / AX -> [ES:DI]
  CMPSB / CMPSW - Compare [DS:SI] with [ES:DI]
  SCASB / SCASW - Compare AL / AX with [ES:DI]

## Prefixes (repeat CX times)
  REP         - Repeat while CX != 0 (used with MOVS, STOS)
  REPE / REPZ - Repeat while CX != 0 and ZF == 1 (CMPS, SCAS)
  REPNE/REPNZ - Repeat while CX != 0 and ZF == 0 (CMPS, SCAS)",
        example: Some("org 100h\ncld\nmov si, offset src\nmov di, offset dst\nmov cx, 5\nrep movsb\nmov ah, 09h\nmov dx, offset dst\nint 21h\nhlt\nsrc db 'HELLO$'\ndst db 6 dup('$')\n"),
    },
    HelpTopic {
        title: "PUSH / POP / CALL / RET / IN / OUT / HLT",
        category: HelpCategory::Instructions,
        keywords: "push pop pushf popf call ret iret in out hlt nop port",
        body: "\
# Stack, Control & Port I/O Instructions

## Stack
  PUSH reg16/mem16/seg   POP reg16/mem16/seg
  PUSHF / POPF           Save/restore 16-bit FLAGS register
  PUSHA / POPA           Push/pop AX, CX, DX, BX, SP, BP, SI, DI

## Port I/O (Virtual Devices)
  IN  AL, imm8 / DX      Read 8-bit value from I/O port
  IN  AX, imm8 / DX      Read 16-bit value from I/O port
  OUT imm8 / DX, AL      Write 8-bit value to I/O port
  OUT imm8 / DX, AX      Write 16-bit value to I/O port

## CPU Control
  HLT - Halt processor execution
  NOP - No operation (1 byte: 90h)",
        example: None,
    },

    // ==================== INTERRUPTS ====================
    HelpTopic {
        title: "INT 21h - DOS Services (Console, Strings, Exit, Files)",
        category: HelpCategory::Interrupts,
        keywords: "int 21h dos print string ah 09h 01h 02h 0ah 4ch file open read write memory",
        body: "\
# INT 21h - MS-DOS System Calls

Select function in AH, then call INT 21h:

## Console I/O
  AH = 01h : Read char with echo -> returns ASCII in AL
  AH = 02h : Print char in DL
  AH = 07h : Read char without echo -> AL
  AH = 09h : Print '$'-terminated string at DS:DX
             (emu8086 parity: '$' must appear within 2000 bytes!)
  AH = 0Ah : Buffered line input at DS:DX
             [DX]=max len, [DX+1]=actual len, [DX+2..]=chars
  AH = 0Ch : Flush keyboard buffer, then run AL (01h/06h/07h/08h/0Ah)

## Process & Time
  AH = 2Ah : Get date (CX=year, DH=month, DL=day)
  AH = 2Ch : Get time (CH=hour, CL=min, DH=sec, DL=1/100s)
  AH = 4Ch : Terminate program with exit code in AL

## File & Memory Services
  AH = 3Ch : Create file (DS:DX=ASCIIZ path, CX=attr) -> AX=handle
  AH = 3Dh : Open file (DS:DX=path, AL=mode) -> AX=handle
  AH = 3Eh : Close file (BX=handle)
  AH = 3Fh : Read file (BX=handle, CX=bytes, DS:DX=buf) -> AX=read
  AH = 40h : Write file (BX=handle, CX=bytes, DS:DX=buf) -> AX=written
  AH = 48h / 49h / 4Ah : Allocate / Free / Resize DOS memory blocks",
        example: Some("org 100h\n\nmov ah, 09h\nmov dx, offset hello\nint 21h\n\nmov ah, 4Ch\nmov al, 0\nint 21h\n\nhello db 'INT 21h / AH=09h works!$', 0\n"),
    },
    HelpTopic {
        title: "INT 10h - BIOS Video Services (Text & VGA Mode 13h)",
        category: HelpCategory::Interrupts,
        keywords: "int 10h bios video screen cursor teletype pixel vga mode 13h 03h 0eh 09h 0ch",
        body: "\
# INT 10h - BIOS Video Interrupt

## Video Modes
  AH = 00h, AL = 03h : 80x25 16-color text mode (video RAM at B800:0000)
  AH = 00h, AL = 13h : 320x200 256-color VGA graphics (A000:0000)

## Cursor & Text Output
  AH = 02h : Set cursor position (BH=page, DH=row 0..24, DL=col 0..79)
  AH = 03h : Get cursor position -> DH=row, DL=col
  AH = 06h : Scroll window up (AL=lines, BH=attr, CX=top-left, DX=bot-right)
  AH = 09h : Write char & attribute at cursor (AL=char, BL=color, CX=count)
  AH = 0Eh : Teletype output (AL=ASCII char, advances cursor; handles CR/LF/BS)

## Graphics Pixel (Mode 13h)
  AH = 0Ch : Put pixel (AL=color 0..255, CX=x, DX=y)
  AH = 0Dh : Get pixel (CX=x, DX=y) -> AL=color",
        example: Some("org 100h\n\nmov ah, 0Eh\nmov al, 'H'\nint 10h\nmov al, 'i'\nint 10h\nmov al, '!'\nint 10h\nhlt\n"),
    },
    HelpTopic {
        title: "INT 16h / 1Ah / 33h / 17h / 19h - Keyboard, Clock, Mouse",
        category: HelpCategory::Interrupts,
        keywords: "int 16h 1ah 33h 17h 19h keyboard key clock mouse printer reboot",
        body: "\
# Other BIOS & Driver Interrupts

## INT 16h - Keyboard
  AH = 00h : Wait for keypress -> AL = ASCII, AH = scan code
  AH = 01h : Check key buffer -> ZF=1 if empty, ZF=0 if key ready

## INT 1Ah - System Timer
  AH = 00h : Get clock ticks since midnight -> CX:DX (~18.2 ticks/sec)

## INT 33h - Mouse Driver
  AX = 0000h : Reset mouse (returns AX=FFFFh if available)
  AX = 0003h : Get position & buttons (BX=buttons, CX=x, DX=y)

## INT 17h - Parallel Printer
  AH = 00h : Print char AL to printer (DX=port 0)

## INT 19h - Bootstrap Loader
  Reboots / reloads the emulated system.",
        example: None,
    },

    // ==================== DIRECTIVES ====================
    HelpTopic {
        title: "File Templates: COM, EXE, BIN, BOOT",
        category: HelpCategory::Directives,
        keywords: "directive org 100h make_com make_exe make_bin make_boot segment ends model",
        body: "\
# Output Formats & emu8086 Directives

## 1. COM Program (default)
  org 100h
  Single 64 KB segment (CS=DS=ES=SS=0700h), starts at IP=0100h.
  Smallest and simplest format for labs and exercises.

## 2. EXE Program
  data segment ... ends
  code segment ... ends
  end start
  Supports separate data, stack, and code segments (@DATA / @CODE).

## 3. Raw Binary (#make_bin#)
  #make_bin#
  #LOAD_SEGMENT=0500h#
  #LOAD_OFFSET=0000h#

## 4. Boot Sector (#make_boot#)
  #make_boot#
  org 7C00h
  Generates a 512-byte bootable sector loaded at 0000:7C00h.",
        example: None,
    },
    HelpTopic {
        title: "EQU / PROC / MACRO / INCLUDE / #start=...#",
        category: HelpCategory::Directives,
        keywords: "directive equ proc endp macro endm include name start virtual device",
        body: "\
# Assembler Directives

## Constants & Symbols
  MAX_LEN EQU 32          ; compile-time constant (no RAM used)
  NAME \"myprog\"           ; sets output binary name

## Procedures & Macros
  my_fn PROC
      ...
      RET
  my_fn ENDP

  PRINT_CHAR MACRO ch
      MOV AH, 0Eh
      MOV AL, ch
      INT 10h
  ENDM

## Include Files
  INCLUDE 'emu8086.inc'   ; pulls in library macros/procedures

## Virtual Device Auto-Attach
  #start=led_display.exe#
  #start=traffic_lights.exe#
  #start=stepper_motor.exe#
  #start=thermometer.exe#
  #start=robot.exe#
  #start=printer.exe#",
        example: None,
    },

    // ==================== MEMORY & I/O ====================
    HelpTopic {
        title: "1 MB 8086 Real-Mode Memory Map",
        category: HelpCategory::MemoryIo,
        keywords: "memory map ivt bda com vga cga bios segment address",
        body: "\
# 8086 Real-Mode 1 MB Memory Map

  0000:0000 - 0000:03FF  (1 KB)   IVT - Interrupt Vector Table (256 x 4B)
  0040:0000 - 0040:00FF  (256 B)  BDA - BIOS Data Area
  0700:0000 - 0700:00FF  (256 B)  PSP - Program Segment Prefix
  0700:0100 - 0700:FFFF  (~64 KB) Default .COM Program & Stack
  A000:0000 - A000:FFFF  (64 KB)  VGA Mode 13h Graphics Framebuffer
  B800:0000 - B800:7FFF  (32 KB)  CGA/VGA Color Text Video RAM (80x25)
                                  2 bytes per cell: [char, attr]
  F000:0000 - FFFF:000F  (64 KB)  ROM BIOS Area

Tip: In Quick View -> Memory, use the IVT / BDA / COM / VGA / CGA / BIOS
buttons to jump directly to any region, or Poke Byte to edit live RAM.",
        example: None,
    },
    HelpTopic {
        title: "Virtual Device I/O Ports (LED, Traffic, Stepper, Thermo, Robot)",
        category: HelpCategory::MemoryIo,
        keywords: "io ports led 199 traffic 4 stepper 7 thermometer 125 127 robot 9 10 11 printer 130",
        body: "\
# emu8086 Virtual Device I/O Ports

Use IN / OUT instructions to control built-in virtual hardware
(open them from Emulator -> Devices menu):

  Port 199 (0C7h) - LED Display (16-bit signed integer via OUT 199, AX)
  Port 4          - Traffic Lights (16-bit bitmask via OUT 4, AX)
  Port 7          - Stepper Motor (half/full step phase via OUT 7, AL)
  Port 125        - Thermometer Sensor (IN AL, 125 reads temp in C)
  Port 127        - Heater Control (OUT 127, 1 = ON, 0 = OFF)
  Port 9 / 10 / 11- Robot Command / Data / Status
  Port 130        - Printer (OUT 130, AL prints ASCII character)",
        example: Some("org 100h\n\nmov ax, 408\nout 199, ax     ; display 408 on LED Display\nmov ax, 0249h\nout 4, ax       ; set Traffic Lights\nhlt\n"),
    },
];

/// Title of topic `i` in the current language.
pub fn topic_title(i: usize) -> &'static str {
    if crate::i18n::is_tr() {
        if let Some(t) = HELP_TOPICS_TR.get(i) {
            return t.title;
        }
    }
    HELP_TOPICS[i].title
}

/// Body of topic `i` in the current language.
pub fn topic_body(i: usize) -> &'static str {
    if crate::i18n::is_tr() {
        if let Some(t) = HELP_TOPICS_TR.get(i) {
            return t.body;
        }
    }
    HELP_TOPICS[i].body
}

/// Runnable example of topic `i` (comments translated in Turkish when available).
pub fn topic_example(i: usize) -> Option<&'static str> {
    if crate::i18n::is_tr() {
        if let Some(Some(ex)) = HELP_TOPICS_TR.get(i).map(|t| t.example) {
            return Some(ex);
        }
    }
    HELP_TOPICS[i].example
}

pub fn filter_help_topics(category: HelpCategory, query: &str) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    HELP_TOPICS
        .iter()
        .enumerate()
        .filter(|(idx, t)| {
            let idx = *idx;
            if category != HelpCategory::All && t.category != category {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            t.keywords.to_ascii_lowercase().contains(&q)
                || t.title.to_lowercase().contains(&q)
                || t.body.to_lowercase().contains(&q)
                || topic_title(idx).to_lowercase().contains(&q)
                || topic_body(idx).to_lowercase().contains(&q)
        })
        .map(|(idx, _)| idx)
        .collect()
}

pub struct HelpWindow {
    pub win: Win95Window,
    pub search_entry: *mut GtkWidget,
    pub list_canvas: *mut GtkWidget,
    pub doc_tv: *mut GtkWidget,
    pub btn_load_ex: *mut GtkWidget,
    pub status_lbl: *mut GtkWidget,
    pub category: RefCell<HelpCategory>,
    pub filtered: RefCell<Vec<usize>>,
    pub selected: RefCell<usize>,
}

impl HelpWindow {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        let win = Win95Window::new(
            "help",
            "emu8086 Help & 8086 Reference",
            840,
            560,
            false,
            Some(on_state_change),
        );

        // 1. Top Search + Category Bar
        let top = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        add_class(top, "win95-toolbar");
        let search_entry = gtk_entry_new();
        gtk_entry_set_width_chars(search_entry, 24);
        gtk_widget_set_tooltip_text(
            search_entry,
            cstr("Filter instructions, interrupts, tutorials, or ports").as_ptr(),
        );
        let btn_clear = new_button("Clear");
        gtk_box_pack_start(top, new_label("Search:"), GFALSE, GFALSE, 3);
        gtk_box_pack_start(top, search_entry, GFALSE, GFALSE, 2);
        gtk_box_pack_start(top, btn_clear, GFALSE, GFALSE, 2);
        gtk_box_pack_start(top, gtk_separator_new(GTK_ORIENTATION_VERTICAL), GFALSE, GFALSE, 4);

        let cats = [
            ("All", 0usize),
            ("Instructions", 1),
            ("Interrupts", 2),
            ("Tutorials", 3),
            ("Directives", 4),
            ("Memory & I/O", 5),
        ];
        for (lbl, cid) in cats {
            let b = new_button(lbl);
            gtk_box_pack_start(top, b, GFALSE, GFALSE, 1);
            connect_signal(
                b,
                "clicked",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_help_cat,
                ),
                cid as gpointer,
            );
        }
        gtk_box_pack_start(win.content_box, top, GFALSE, GFALSE, 0);

        // 2. Two-column Body: Left topic list + Right rich formatted doc pane
        let body = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        gtk_container_set_border_width(body, 4);

        let sw_list = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw_list, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        gtk_scrolled_window_set_overlay_scrolling(sw_list, GFALSE);
        add_class(sw_list, "win95-sunken");
        gtk_widget_set_size_request(sw_list, 255, 420);
        let list_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(list_canvas, 240, (HELP_TOPICS.len() * 22 + 12) as i32);
        gtk_widget_add_events(list_canvas, GDK_BUTTON_PRESS_MASK);
        gtk_container_add(sw_list, list_canvas);
        gtk_box_pack_start(body, sw_list, GFALSE, GFALSE, 2);

        let right_col = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
        let sw_doc = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw_doc, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        add_class(sw_doc, "win95-sunken");
        let doc_tv = gtk_text_view_new();
        gtk_text_view_set_monospace(doc_tv, GTRUE);
        gtk_text_view_set_editable(doc_tv, GFALSE);
        gtk_text_view_set_wrap_mode(doc_tv, GTK_WRAP_WORD_CHAR);
        gtk_text_view_set_left_margin(doc_tv, 8);
        gtk_text_view_set_right_margin(doc_tv, 8);
        init_help_doc_tags(gtk_text_view_get_buffer(doc_tv));
        gtk_container_add(sw_doc, doc_tv);
        gtk_box_pack_start(right_col, sw_doc, GTRUE, GTRUE, 0);

        let action_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let btn_load_ex = new_button("Load Example in Editor");
        gtk_widget_set_tooltip_text(
            btn_load_ex,
            cstr("Copy this topic's runnable 8086 example into the main code editor").as_ptr(),
        );
        gtk_box_pack_start(action_row, btn_load_ex, GFALSE, GFALSE, 2);
        gtk_box_pack_start(right_col, action_row, GFALSE, GFALSE, 2);

        gtk_box_pack_start(body, right_col, GTRUE, GTRUE, 2);
        gtk_box_pack_start(win.content_box, body, GTRUE, GTRUE, 2);

        // 3. Status bar
        let status_lbl = new_label(&format!(
            "emu8086-native v{} Built-in Reference | Press F1 in Editor for context help",
            env!("CARGO_PKG_VERSION")
        ));
        add_class(status_lbl, "win95-status");
        gtk_label_set_xalign(status_lbl, 0.0);
        gtk_box_pack_start(win.content_box, status_lbl, GFALSE, GFALSE, 1);

        // Signals
        connect_signal(
            search_entry,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_help_search_changed,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_clear,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_help_clear,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            list_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_help_list_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            list_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_help_list_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_load_ex,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_help_load_example,
            ),
            std::ptr::null_mut(),
        );

        let hw = Self {
            win,
            search_entry,
            list_canvas,
            doc_tv,
            btn_load_ex,
            status_lbl,
            category: RefCell::new(HelpCategory::All),
            filtered: RefCell::new((0..HELP_TOPICS.len()).collect()),
            selected: RefCell::new(0),
        };
        hw.render_selected();
        hw
    }

    pub unsafe fn open_with_query(&self, query: &str) {
        *self.category.borrow_mut() = HelpCategory::All;
        set_entry_text(self.search_entry, query);
        self.apply_filter();
        self.win.present();
    }

    pub unsafe fn apply_filter(&self) {
        let cat = *self.category.borrow();
        let q = get_entry_text(self.search_entry);
        let list = filter_help_topics(cat, &q);
        let req_h = ((list.len().max(1) * 22) + 16).max(380) as i32;
        // Wide enough for the longest listed title (11 px font); the list scrolls sideways.
        let longest = list.iter().map(|&i| topic_title(i).chars().count()).max().unwrap_or(0);
        let req_w = (50 + longest as i32 * 6).max(240);
        gtk_widget_set_size_request(self.list_canvas, req_w, req_h);
        *self.filtered.borrow_mut() = list;
        *self.selected.borrow_mut() = 0;
        gtk_widget_queue_draw(self.list_canvas);
        self.render_selected();
    }

    pub unsafe fn render_selected(&self) {
        let list = self.filtered.borrow();
        let sel = *self.selected.borrow();
        let count = list.len();
        if let Some(&topic_idx) = list.get(sel) {
            let topic = &HELP_TOPICS[topic_idx];
            let mut full = String::from(topic_body(topic_idx));
            if let Some(ex) = topic_example(topic_idx) {
                full.push_str(&crate::i18n::t("\n\n## Runnable Example\n"));
                for line in ex.lines() {
                    full.push_str("  ");
                    full.push_str(line);
                    full.push('\n');
                }
            }
            set_text_view_text(self.doc_tv, &full);
            style_help_doc(gtk_text_view_get_buffer(self.doc_tv), &full);
            gtk_widget_set_sensitive(
                self.btn_load_ex,
                if topic_example(topic_idx).is_some() { GTRUE } else { GFALSE },
            );
            set_label_text(
                self.status_lbl,
                &crate::i18n::tf(
                    "Showing {} ({}/{}) | Category: {}",
                    &[
                        topic_title(topic_idx),
                        &(sel + 1).to_string(),
                        &count.to_string(),
                        topic.category.tag(),
                    ],
                ),
            );
        } else {
            set_text_view_text(
                self.doc_tv,
                &crate::i18n::t("No matching help topics found. Try clearing the search filter."),
            );
            gtk_widget_set_sensitive(self.btn_load_ex, GFALSE);
            set_label_text(self.status_lbl, "0 matching topics");
        }
    }
}

unsafe fn init_help_doc_tags(buf: *mut GtkTextBuffer) {
    let c_fg = cstr("foreground");
    let c_bg = cstr("background");
    let c_wt = cstr("weight");
    gtk_text_buffer_create_tag(
        buf,
        cstr("h1").as_ptr(),
        c_fg.as_ptr(),
        cstr("#000080").as_ptr(),
        c_wt.as_ptr(),
        700i32,
        std::ptr::null::<libc::c_char>(),
    );
    gtk_text_buffer_create_tag(
        buf,
        cstr("h2").as_ptr(),
        c_fg.as_ptr(),
        cstr("#800000").as_ptr(),
        c_wt.as_ptr(),
        700i32,
        std::ptr::null::<libc::c_char>(),
    );
    gtk_text_buffer_create_tag(
        buf,
        cstr("code").as_ptr(),
        c_fg.as_ptr(),
        cstr("#0000AA").as_ptr(),
        c_bg.as_ptr(),
        cstr("#F2F2EC").as_ptr(),
        std::ptr::null::<libc::c_char>(),
    );
}

unsafe fn style_help_doc(buf: *mut GtkTextBuffer, text: &str) {
    let mut s_iter = GtkTextIter::default();
    let mut e_iter = GtkTextIter::default();
    let mut char_off = 0usize;
    for line in text.split('\n') {
        let len = line.chars().count();
        let tag = if line.starts_with("# ") {
            Some("h1")
        } else if line.starts_with("## ") {
            Some("h2")
        } else if line.starts_with("  ") && !line.trim().is_empty() {
            Some("code")
        } else {
            None
        };
        if let Some(t) = tag {
            gtk_text_buffer_get_iter_at_offset(buf, &mut s_iter, char_off as i32);
            gtk_text_buffer_get_iter_at_offset(buf, &mut e_iter, (char_off + len) as i32);
            gtk_text_buffer_apply_tag_by_name(buf, cstr(t).as_ptr(), &s_iter, &e_iter);
        }
        char_off += len + 1;
    }
}

unsafe extern "C" fn on_help_search_changed(_w: *mut GtkWidget, _data: gpointer) {
    with_app(|app| {
        app.help_win.apply_filter();
    });
}

unsafe extern "C" fn on_help_clear(_w: *mut GtkWidget, _data: gpointer) {
    with_app(|app| {
        *app.help_win.category.borrow_mut() = HelpCategory::All;
        set_entry_text(app.help_win.search_entry, "");
        app.help_win.apply_filter();
    });
}

unsafe extern "C" fn on_help_cat(_w: *mut GtkWidget, data: gpointer) {
    let cat = match data as usize {
        1 => HelpCategory::Instructions,
        2 => HelpCategory::Interrupts,
        3 => HelpCategory::Tutorials,
        4 => HelpCategory::Directives,
        5 => HelpCategory::MemoryIo,
        _ => HelpCategory::All,
    };
    with_app(|app| {
        *app.help_win.category.borrow_mut() = cat;
        app.help_win.apply_filter();
    });
}

unsafe extern "C" fn on_help_list_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(240) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(380) as f64;
    let row_h = 22.0;

    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    cairo_select_font_face(cr, cstr("Tahoma").as_ptr(), 0, 0);
    cairo_set_font_size(cr, 11.0);

    with_app(|app| {
        let list = app.help_win.filtered.borrow();
        let sel = *app.help_win.selected.borrow();
        for (row, &topic_idx) in list.iter().enumerate() {
            let y = (row as f64) * row_h;
            let topic = &HELP_TOPICS[topic_idx];
            let is_sel = row == sel;

            if is_sel {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if row % 2 == 1 {
                cairo_set_source_rgb(cr, 0.965, 0.965, 0.95);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            }

            // Category pill text
            if is_sel {
                cairo_set_source_rgb(cr, 0.78, 0.88, 1.0);
            } else {
                cairo_set_source_rgb(cr, 0.45, 0.45, 0.5);
            }
            let tag = format!("[{}]", topic.category.tag());
            cairo_move_to(cr, 5.0, y + 15.0);
            cairo_show_text(cr, cstr(&tag).as_ptr());

            // Topic title
            if is_sel {
                cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            } else {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
            }
            cairo_move_to(cr, 44.0, y + 15.0);
            cairo_show_text(cr, cstr(topic_title(topic_idx)).as_ptr());
        }
    });
    GFALSE
}

unsafe extern "C" fn on_help_list_click(
    _widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    let row = ((*ev).y / 22.0) as usize;
    with_app(|app| {
        let len = app.help_win.filtered.borrow().len();
        if row < len {
            *app.help_win.selected.borrow_mut() = row;
            gtk_widget_queue_draw(app.help_win.list_canvas);
            app.help_win.render_selected();
        }
    });
    GTRUE
}

unsafe extern "C" fn on_help_load_example(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let ex_opt = {
            let list = app.help_win.filtered.borrow();
            let sel = *app.help_win.selected.borrow();
            list.get(sel)
                .and_then(|&idx| topic_example(idx).map(|e| (topic_title(idx), e)))
        };
        if let Some((title, code)) = ex_opt {
            app.current_file = None;
            app.main_win.tabs.new_tab("help_example.asm", None, code);
            load_active_tab_into_view(app);
            lsp_notify_open(app);
            set_label_text(
                app.main_win.status_lbl,
                &format!("Loaded Help example: {}", title),
            );
            app.main_win.win.present();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{filter_help_topics, HelpCategory, HELP_TOPICS};

    #[test]
    fn help_search_and_category_filter_work() {
        let all = filter_help_topics(HelpCategory::All, "");
        assert_eq!(all.len(), HELP_TOPICS.len());

        let int21 = filter_help_topics(HelpCategory::Interrupts, "21h");
        assert!(!int21.is_empty());
        assert!(HELP_TOPICS[int21[0]].title.contains("INT 21h"));

        let mov = filter_help_topics(HelpCategory::Instructions, "xchg");
        assert!(!mov.is_empty());
        assert!(HELP_TOPICS[mov[0]].title.contains("MOV"));
    }
}
