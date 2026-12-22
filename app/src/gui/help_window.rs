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
use std::cell::{Cell, RefCell};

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

## Quick Workflow in RetroProc
  1. Write code or click New to pick COM / EXE / BIN / BOOT template.
  2. Click Emulate (or Compile) to assemble and open the emulator.
  3. Use Step Back, Step Forward, Run, or click a line to toggle a red breakpoint.",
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
        example: Some(r#"org 100h
mov al, 127
add al, 1         ; AL = 80h: OF=1, SF=1, CF=0
mov bl, 255
add bl, 1         ; BL = 0: CF=1, ZF=1, OF=0
mov cl, 10110010b ; same as 0B2h and 178
mov dl, 'A'       ; same as 41h and 65
hlt
"#),
    },
    HelpTopic {
        title: "6. Printing Decimal Numbers",
        category: HelpCategory::Tutorials,
        keywords: "tutorial print number decimal digit ascii div 10 convert",
        body: "\
# Printing a Number in Decimal

INT 21h and INT 10h print CHARACTERS, not numbers. A number must first be
split into digits, and each digit turned into its ASCII code.

## Method
  1. Divide the number by 10. The remainder is the last digit.
  2. PUSH the remainder and count it.
  3. Repeat until the quotient is 0.
  4. POP the digits back (they come out in the right order),
     add '0' (30h) and print.

## Notes
  DIV BX divides DX:AX, so DX must be 0 before every division.
  For a negative number print '-' first, then NEG the value.
  PRINT_NUM in emu8086.inc does the same job.",
        example: Some(r#"org 100h
mov ax, 1234
mov bx, 10
xor cx, cx        ; digit counter
split:
    xor dx, dx    ; DIV uses DX:AX
    div bx        ; DX = last digit
    push dx
    inc cx
    test ax, ax
    jnz split
show:
    pop dx
    add dl, '0'   ; digit -> ASCII
    mov ah, 02h
    int 21h
    loop show
hlt
"#),
    },
    HelpTopic {
        title: "7. Printing Hex & Binary",
        category: HelpCategory::Tutorials,
        keywords: "tutorial print hex binary nibble rol shl bits convert",
        body: "\
# Printing in Hexadecimal and Binary

One hex digit is exactly 4 bits (a nibble), so no division is needed.

## Hexadecimal
  Rotate left by 4: the top nibble moves to the low 4 bits.
  Mask it with AND 0Fh and add '0'.
  If the result is above '9', add 7 more to reach 'A'..'F'.

## Binary
  SHL BX, 1 moves the top bit into CF.
  Print '1' if CF = 1, otherwise '0'. Repeat 16 times:
  next: mov dl, '0'
        shl bx, 1
        adc dl, 0      ; '0' + CF
        mov ah, 02h
        int 21h
        loop next",
        example: Some(r#"org 100h
mov bx, 0A5F0h
mov cx, 4         ; 4 hex digits
next:
    push cx
    mov cl, 4
    rol bx, cl    ; top nibble -> bits 0-3
    pop cx
    mov dl, bl
    and dl, 0Fh
    add dl, '0'
    cmp dl, '9'
    jbe put
    add dl, 7     ; 'A'..'F'
put:
    mov ah, 02h
    int 21h
    loop next
hlt
"#),
    },
    HelpTopic {
        title: "8. Reading a Number from the Keyboard",
        category: HelpCategory::Tutorials,
        keywords: "tutorial keyboard input read number scan digit ascii enter 0dh",
        body: "\
# Reading a Number from the Keyboard

INT 21h / AH=01h returns one key as ASCII: the key 4 gives 34h, not 4.

## Method
  value = 0
  for each key until Enter (0Dh):
      digit = key - '0'
      value = value * 10 + digit

## Notes
  MUL BX writes DX:AX, so DX is lost. Keep nothing important there.
  Check that the key is between '0' and '9' if the user may type letters.
  16 bits hold 0..65535; a larger input overflows silently.
  SCAN_NUM in emu8086.inc also handles '-' and Backspace.",
        example: Some(r#"org 100h
xor bx, bx        ; BX = value
read:
    mov ah, 01h   ; key with echo
    int 21h
    cmp al, 0Dh   ; Enter?
    je done
    sub al, '0'   ; ASCII -> digit
    xor ah, ah
    mov cx, ax
    mov ax, 10
    mul bx        ; AX = value * 10
    add ax, cx
    mov bx, ax
    jmp read
done:
hlt               ; type 407: BX = 407
"#),
    },
    HelpTopic {
        title: "9. Reading & Changing Strings",
        category: HelpCategory::Tutorials,
        keywords: "tutorial string input buffer 0ah upper lower case length reverse",
        body: "\
# Reading & Changing Strings

## Buffered input: INT 21h / AH=0Ah
  buf db 20, ?, 20 dup('$')
  buf+0 : maximum length (you set it, Enter included)
  buf+1 : number of characters typed (DOS fills it, Enter excluded)
  buf+2 : the characters, followed by 0Dh

## Printing the result
  AH=09h stops at '$', so the 0Dh after the text would also be printed.
  Replace it: buf[2 + length] = '$'.

## Upper / lower case
  'a' - 'A' = 20h, so one bit separates the two cases:
  and al, 0DFh    ; to upper case
  or  al, 20h     ; to lower case
  Check first that the character really is a letter.",
        example: Some(r#"org 100h
mov ah, 0Ah
mov dx, offset buf
int 21h
xor cx, cx
mov cl, buf[1]    ; typed length
jcxz done
mov si, offset buf + 2
upper:
    mov al, [si]
    cmp al, 'a'
    jb skip
    cmp al, 'z'
    ja skip
    and al, 0DFh  ; clear bit 5
    mov [si], al
skip:
    inc si
    loop upper
mov byte ptr [si], '$'
mov ah, 09h
mov dx, offset buf + 2
int 21h
done:
hlt
buf db 20, ?, 20 dup('$')
"#),
    },
    HelpTopic {
        title: "10. Arrays: Maximum & Bubble Sort",
        category: HelpCategory::Tutorials,
        keywords: "tutorial array max min search bubble sort swap xchg nested loop",
        body: "\
# Working with Arrays

## Index rules
  Byte array : element i is at arr + i      (INC SI)
  Word array : element i is at arr + 2 * i  (ADD SI, 2)

## Finding the maximum
  Take the first element, then replace it whenever a larger one appears.
  Use JA / JB for unsigned data and JG / JL for signed data.

## Bubble sort
  Compare neighbours and swap them when they are in the wrong order.
  After one pass the largest element is at the end, so n-1 passes are enough.
  Nested LOOPs share CX: PUSH CX before the inner loop, POP it after.",
        example: Some(r#"org 100h
mov cx, 4             ; n - 1 passes
outer:
    push cx
    mov si, offset nums
inner:
    mov al, [si]
    cmp al, [si+1]
    jbe ordered
    xchg al, [si+1]   ; swap neighbours
    mov [si], al
ordered:
    inc si
    loop inner
    pop cx
    loop outer
mov cx, 5
mov si, offset nums
show:
    mov dl, [si]
    add dl, '0'
    mov ah, 02h
    int 21h
    inc si
    loop show         ; prints 12579
hlt
nums db 5, 2, 9, 1, 7
"#),
    },
    HelpTopic {
        title: "11. Writing Directly to Video Memory",
        category: HelpCategory::Tutorials,
        keywords: "tutorial video memory b800h attribute color text screen stosw",
        body: "\
# Writing Directly to Video Memory

In text mode the screen is an array of 2-byte cells at B800:0000.

## Cell address
  offset = (row * 80 + column) * 2
  byte 0 : ASCII character
  byte 1 : attribute = background * 16 + foreground

## Colors
  0 black   1 blue     2 green   3 cyan
  4 red     5 magenta  6 brown   7 light gray
  8..15 are the bright versions (14 = yellow, 15 = white).
  1Eh = yellow on blue, 07h = the default light gray on black.

## Why use it
  Much faster than INT 10h, and the cursor does not move.
  STOSW writes character (AL) and attribute (AH) in one step.",
        example: Some(r#"org 100h
mov ax, 0B800h
mov es, ax
mov di, (12*80+37)*2  ; row 12, column 37
mov si, offset msg
mov ah, 1Eh           ; yellow on blue
mov cx, 5
cld
put:
    lodsb
    stosw             ; character + attribute
    loop put
hlt
msg db 'HELLO'
"#),
    },
    HelpTopic {
        title: "12. Common Mistakes",
        category: HelpCategory::Tutorials,
        keywords: "tutorial error mistake debug bug offset byte ptr dx div loop ret",
        body: "\
# Common Mistakes

## Data runs as code
  Put DB / DW after HLT, RET or a JMP. The CPU executes whatever IP reaches.

## Value instead of address
  mov dx, msg          ; loads the first bytes of msg
  mov dx, offset msg   ; loads its address (what AH=09h needs)

## DX not cleared before a 16-bit DIV
  DIV BX divides DX:AX. Leftover DX gives a wrong result or INT 0.

## Size is not known
  mov [bx], 5            ; byte or word?
  mov byte ptr [bx], 5   ; clear

## Digit and character mixed up
  5 is a number, '5' is 35h. Add or subtract '0' to convert.

## Wrong jump after CMP
  JA / JB are for unsigned, JG / JL for signed values.
  0FFh is above 1 (255) but less than 1 (-1).

## LOOP problems
  CX is changed inside the loop body, or CX is 0 at the start.

## Stack not balanced
  Every PUSH in a procedure needs a POP before RET.",
        example: Some(r#"org 100h
mov ax, 1000
xor dx, dx            ; without this DIV is wrong
mov bx, 300
div bx                ; AX = 3, DX = 100
mov bx, offset cell
mov byte ptr [bx], al ; size is explicit
mov dl, [bx]
add dl, '0'           ; number -> character
mov ah, 02h
int 21h
hlt                   ; stop before the data
cell db ?
"#),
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
  Divide by zero or quotient overflow triggers INT 00h.

## Range of the Quotient
  DIV   8-bit: 0..255         16-bit: 0..65535
  IDIV  8-bit: -127..127      16-bit: -32767..32767 (on the 8086)
  1000 / 3 does not fit in AL: use a 16-bit divisor.",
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
  JLE / JNG  - Less or Equal (ZF=1 or SF!=OF)

## Single-Flag Jumps
  JC / JNC   - Carry set / clear          JS / JNS - Negative / positive
  JO / JNO   - Overflow / no overflow     JP / JNP - Even / odd parity
  JCXZ       - CX = 0 (looks at the register, not at a flag)

## Range
  On the 8086 these jumps reach only -128..+127 bytes. For a farther
  label the assembler writes the opposite jump followed by a JMP.",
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
  RCL / RCR dst, cnt - Rotate through Carry Flag (9-bit or 17-bit ring)

## Flags
  CF = the last bit shifted out. Shifts also set ZF, SF and PF;
  rotates change only CF and OF.

## Notes
  With CL the 8086 uses the whole count: SHL AX, CL with CL = 16 or more
  gives 0. The 80186 and later use only the low 5 bits of the count.
  SAR rounds down: -5 SAR 1 = -3, but IDIV by 2 gives -2.",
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
        example: Some(r#"org 100h
mov ax, 1111h
mov bx, 2222h
push ax
push bx
pop ax            ; AX = 2222h
pop bx            ; BX = 1111h: swapped
mov cx, 5
push cx           ; argument on the stack
call square       ; AX = 25
hlt
square proc
    push bp
    mov bp, sp
    mov ax, [bp+4]; [bp]=BP, [bp+2]=IP
    mul ax
    pop bp
    ret 2         ; also removes the argument
square endp
"#),
    },
    HelpTopic {
        title: "CBW / CWD / XLAT / LDS / LES - Convert & Load",
        category: HelpCategory::Instructions,
        keywords: "cbw cwd xlat xlatb lds les sign extend table lookup pointer far",
        body: "\
# Sign Extension, Table Lookup & Far Pointers

## CBW / CWD
  CBW : AL -> AX      (copies bit 7 of AL into all of AH)
  CWD : AX -> DX:AX   (copies bit 15 of AX into all of DX)
  Use them before IDIV. For unsigned values clear AH or DX instead.
  Flags: NONE.

## XLAT / XLATB
  AL = [DS:BX + AL]. BX points to a table of up to 256 bytes.
  Typical use: digit to 7-segment code, number to hex character.
  Flags: NONE.

## LDS reg16, mem   /   LES reg16, mem
  Loads a 4-byte far pointer: first word -> reg16, second word -> DS or ES.
  Flags: NONE.",
        example: Some(r#"org 100h
mov al, -5
cbw               ; AX = 0FFFBh (-5)
cwd               ; DX = 0FFFFh
mov bx, offset hexdig
mov al, 11
xlat              ; AL = hexdig[11] = 'B'
mov ah, 0Eh
int 10h
hlt
hexdig db '0123456789ABCDEF'
"#),
    },
    HelpTopic {
        title: "DAA / DAS / AAA / AAS / AAM / AAD - BCD Arithmetic",
        category: HelpCategory::Instructions,
        keywords: "daa das aaa aas aam aad bcd decimal adjust packed unpacked ascii",
        body: "\
# BCD (Binary Coded Decimal) Arithmetic

Packed BCD keeps two decimal digits in a byte (47h means 47).
Unpacked BCD keeps one digit in a byte (04h 07h).

## Packed
  DAA : corrects AL after ADD / ADC
  DAS : corrects AL after SUB / SBB

## Unpacked
  AAA : corrects AL after ADD, carries into AH
  AAS : corrects AL after SUB, borrows from AH
  AAM : after MUL,  AH = AL / 10, AL = AL % 10
  AAD : before DIV, AL = AH * 10 + AL, AH = 0

## Tip
  AAM splits any number 0..99 into two digits in one instruction.
  Add 3030h to AX to turn both digits into ASCII.",
        example: Some(r#"org 100h
mov al, 47h
add al, 35h       ; AL = 7Ch
daa               ; AL = 82h (47 + 35 = 82)
mov al, 7
mov bl, 8
mul bl            ; AX = 56
aam               ; AH = 5, AL = 6
add ax, 3030h     ; two ASCII digits
mov bx, ax
mov ah, 02h
mov dl, bh
int 21h
mov dl, bl
int 21h
hlt
"#),
    },
    HelpTopic {
        title: "CLC / STC / CMC / CLD / STD / CLI / STI / LAHF / SAHF - Flags",
        category: HelpCategory::Instructions,
        keywords: "clc stc cmc cld std cli sti lahf sahf pushf popf flag carry direction interrupt",
        body: "\
# Flag Control Instructions

  CLC / STC / CMC : CF = 0 / CF = 1 / CF = NOT CF
  CLD / STD       : DF = 0 (string ops go up) / DF = 1 (go down)
  CLI / STI       : IF = 0 (hardware interrupts off) / IF = 1 (on)
  LAHF            : AH = low byte of FLAGS (SF ZF - AF - PF - CF)
  SAHF            : low byte of FLAGS = AH
  PUSHF / POPF    : save / restore all 16 bits

## Uses
  CF is the usual way to report an error from a procedure:
  CLC before RET for success, STC for failure, then JC in the caller.
  DOS file functions do exactly this.

## Reading one flag
  PUSHF + POP AX gives every flag: bit 0 CF, 2 PF, 4 AF, 6 ZF, 7 SF,
  8 TF, 9 IF, 10 DF, 11 OF.",
        example: Some(r#"org 100h
mov al, 12
call check_digit
jc bad            ; CF = 1: not a digit
mov dl, 'Y'
jmp show
bad:
mov dl, 'N'
show:
mov ah, 02h
int 21h
hlt
check_digit proc  ; CF = 0 if AL is 0..9
    cmp al, 9
    ja fail
    clc
    ret
fail:
    stc
    ret
check_digit endp
"#),
    },
    HelpTopic {
        title: "JMP / CALL / RET / INT / IRET - Program Flow",
        category: HelpCategory::Instructions,
        keywords: "jmp call ret retf int into iret near far short jump table indirect",
        body: "\
# Unconditional Program Flow

## JMP target
  Short : 2 bytes, reaches -128..+127 bytes
  Near  : 3 bytes, anywhere in the same segment
  Far   : 5 bytes, JMP segment:offset changes CS too
  The assembler picks short or near by itself.

## CALL / RET
  Near CALL pushes IP; RET pops it.
  Far CALL pushes CS and IP; return with RETF.
  RET n also removes n bytes of arguments.

## INT n / IRET
  INT pushes FLAGS, CS, IP, then jumps to the address at 0000:n*4.
  IRET pops all three. INTO calls INT 4 only if OF = 1.

## Indirect jumps
  jmp bx            ; the address is in BX
  call table[bx]    ; the address is in memory: a jump table
  Table entries are words, so BX = index * 2.",
        example: Some(r#"org 100h
mov bx, 1         ; choice: 0 or 1
shl bx, 1         ; table entries are words
call table[bx]
hlt
show_a:
    mov dl, 'A'
    jmp print
show_b:
    mov dl, 'B'
print:
    mov ah, 02h
    int 21h
    ret
table dw offset show_a, offset show_b
"#),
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
  AH = 48h / 49h / 4Ah : Allocate / Free / Resize DOS memory blocks

## Less Common
  AH = 05h : Send DL to the printer
  AH = 06h : Direct console I/O (DL = FFh reads: ZF = 1 if no key)
  AH = 0Bh : Input status -> AL = FFh if a key is waiting, else 00h
  AH = 0Eh / 19h : Select / get the default drive (0 = A:, 1 = B:)
  AH = 25h / 35h : Set / get an interrupt vector
  AH = 41h / 42h / 56h : Delete / seek / rename a file",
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
  AH = 0Dh : Get pixel (CX=x, DX=y) -> AL=color

## Other Functions
  AH = 01h : Set cursor shape (CH=start line, CL=end line; CH=20h hides it)
  AH = 05h : Select display page (AL=page 0..7)
  AH = 07h : Scroll window down (same registers as AH=06h)
  AH = 08h : Read char & attribute at cursor -> AL=char, AH=attribute
  AH = 13h : Write string (ES:BP=text, CX=length, DH/DL=row/column)
  Scrolling with AL = 0 clears the whole window.",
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
        example: Some(r#"org 100h
again:
    mov ah, 00h   ; wait for a key
    int 16h
    cmp al, 27    ; Esc ends
    je done
    mov ah, 0Eh   ; show the key
    int 10h
    jmp again
done:
hlt
"#),
    },
    HelpTopic {
        title: "INT 21h Files: Create, Write, Read",
        category: HelpCategory::Interrupts,
        keywords: "int 21h file create open close read write seek delete rename handle 3ch 3dh 3eh 3fh 40h 41h 42h 56h error",
        body: "\
# Working with Files (INT 21h)

## Order of calls
  3Ch create  or  3Dh open   -> AX = handle (keep it in BX)
  40h write   /   3Fh read   -> AX = bytes written / read
  3Eh close

## Open modes (AH = 3Dh, AL = mode)
  0 read, 1 write, 2 read and write

## Other functions
  41h : Delete file (DS:DX = path)
  42h : Move file position (AL = 0 start, 1 current, 2 end; CX:DX = offset)
  43h : Get / set attributes
  56h : Rename (DS:DX = old, ES:DI = new)
  39h / 3Ah / 3Bh : Create / remove / change directory
  47h : Get current directory

## Errors
  CF = 1 means failure and AX holds the code:
  2 file not found, 3 path not found, 5 access denied, 6 invalid handle.

## Notes
  Paths end with a 0 byte, not '$'. Names are 8.3 (DATA.TXT).
  AH = 3Ch empties an existing file without asking.",
        example: Some(r#"org 100h
mov ah, 3Ch       ; create
xor cx, cx
mov dx, offset fname
int 21h
jc error
mov bx, ax        ; handle
mov ah, 40h       ; write 5 bytes
mov cx, 5
mov dx, offset text
int 21h
mov ah, 3Eh       ; close
int 21h
mov ax, 3D00h     ; open for reading
mov dx, offset fname
int 21h
jc error
mov bx, ax
mov ah, 3Fh       ; read 5 bytes
mov cx, 5
mov dx, offset buf
int 21h
mov ah, 3Eh
int 21h
mov ah, 09h
mov dx, offset buf
int 21h
hlt
error:
mov ah, 02h
mov dl, 'E'
int 21h
hlt
fname db 'DATA.TXT', 0
text  db 'SAVED'
buf   db 6 dup('$')
"#),
    },
    HelpTopic {
        title: "VGA Graphics: Pixels & Lines (Mode 13h)",
        category: HelpCategory::Interrupts,
        keywords: "int 10h 13h vga graphics pixel line draw a000h color 0ch",
        body: "\
# Drawing in VGA Mode 13h

Mode 13h is 320x200 with 256 colors, one byte per pixel.

## Two ways to draw
  INT 10h / AH=0Ch : AL = color, CX = x, DX = y (simple, slow)
  Memory at A000:0000 : offset = y * 320 + x (fast)

## First 16 colors
  0 black  1 blue  2 green  3 cyan  4 red  5 magenta  6 brown  7 gray
  8..15 bright versions (12 = bright red, 14 = yellow, 15 = white)

## Return to text mode
  mov ax, 0003h
  int 10h

Horizontal line: increase CX. Vertical line: increase DX.",
        example: Some(r#"org 100h
mov ax, 0013h     ; 320x200, 256 colors
int 10h
mov cx, 10        ; x
mov dx, 50        ; y
line:
    mov ah, 0Ch
    mov al, 12    ; bright red
    int 10h
    inc cx
    cmp cx, 110
    jb line
mov ax, 0A000h    ; same thing through memory
mov es, ax
mov di, 60*320+10
mov al, 14        ; yellow
mov cx, 100
cld
rep stosb
hlt
"#),
    },
    HelpTopic {
        title: "Mouse: Position & Clicks (INT 33h)",
        category: HelpCategory::Interrupts,
        keywords: "int 33h mouse click button position show hide cursor",
        body: "\
# Using the Mouse (INT 33h)

  AX = 0000h : Reset -> AX = FFFFh if a mouse exists, BX = button count
  AX = 0001h : Show pointer
  AX = 0002h : Hide pointer
  AX = 0003h : Read -> BX = buttons, CX = x, DX = y
  AX = 0004h : Move pointer to CX, DX

## Buttons in BX
  bit 0 = left, bit 1 = right
  test bx, 1      ; left button down?

## Notes
  In mode 13h x is doubled: pixel x = CX / 2.
  Hide the pointer before drawing under it, then show it again.",
        example: Some(r#"org 100h
mov ax, 0         ; reset
int 33h
cmp ax, 0FFFFh
jne done
mov ax, 1         ; show pointer
int 33h
wait_click:
    mov ax, 3     ; BX buttons, CX x, DX y
    int 33h
    test bx, 1    ; left button?
    jz wait_click
mov ax, 2         ; hide pointer
int 33h
mov ah, 0Eh
mov al, '!'
int 10h
done:
hlt
"#),
    },
    HelpTopic {
        title: "Writing Your Own Interrupt Handler",
        category: HelpCategory::Interrupts,
        keywords: "interrupt handler isr ivt vector int 25h 35h iret divide zero int 0 custom",
        body: "\
# Writing Your Own Interrupt Handler

The table at 0000:0000 holds 256 far addresses, 4 bytes each:
  0000:n*4     : offset of the handler
  0000:n*4 + 2 : segment of the handler

## Installing
  Write the table yourself (example below), or let DOS do it:
  AH = 25h : AL = number, DS:DX = new handler
  AH = 35h : AL = number -> ES:BX = old handler (save it, restore at exit)

## Rules for a handler
  Save every register you change (PUSH / POP).
  Return with IRET, not RET: FLAGS is on the stack too.
  INT clears IF, so hardware interrupts wait until IRET or STI.

## Numbers
  INT 0  : divide error. On the 8086 the saved IP is the instruction
           AFTER the DIV, so IRET simply continues.
  INT 1  : single step      INT 3 : breakpoint     INT 4 : INTO
  60h-67h: free for your programs.",
        example: Some(r#"org 100h
xor ax, ax
mov es, ax        ; ES = 0: vector table
mov word ptr es:[0], offset on_div0
mov word ptr es:[2], cs
mov ax, 10
mov bl, 0
div bl            ; divide by zero -> INT 0
mov ah, 0Eh
mov al, 'K'       ; runs after IRET
int 10h
hlt
on_div0:
    push ax
    mov ah, 0Eh
    mov al, '!'
    int 10h
    pop ax
    iret
"#),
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
        example: Some(r#"data segment
    msg db 'Hello from EXE$'
ends
stack segment
    dw 128 dup(0)
ends
code segment
start:
    mov ax, data  ; DS is not set for you
    mov ds, ax
    mov ah, 09h
    lea dx, msg
    int 21h
    mov ax, 4C00h ; exit, code 0
    int 21h
ends
end start
"#),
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
        example: Some(r#"org 100h
COUNT equ 3
print_char macro c
    mov ah, 0Eh
    mov al, c
    int 10h
endm
mov cx, COUNT
next:
    print_char '*'; expands to 3 instructions
    loop next
call newline
print_char '#'
hlt
newline proc
    print_char 0Dh
    print_char 0Ah
    ret
newline endp
"#),
    },
    HelpTopic {
        title: "emu8086.inc Library (PRINT, SCAN_NUM, PRINT_NUM ...)",
        category: HelpCategory::Directives,
        keywords: "include emu8086.inc print printn putc gotoxy cursoroff scan_num print_num get_string print_string clear_screen pthis define",
        body: "\
# The emu8086.inc Library

Write INCLUDE 'emu8086.inc' at the top of the file.

## Macros (ready to use)
  PUTC 'A'            : prints one character
  PRINT 'text'        : prints text
  PRINTN 'text'       : prints text and moves to a new line
  GOTOXY col, row     : moves the cursor
  CURSOROFF / CURSORON: hides / shows the text cursor

## Procedures (CALL name, and add DEFINE_name before END)
  SCAN_NUM      : reads a signed number -> CX
  PRINT_NUM     : prints AX as signed (also needs DEFINE_PRINT_NUM_UNS)
  PRINT_NUM_UNS : prints AX as unsigned
  GET_STRING    : reads text to DS:DI, DX = buffer size, ends with 0
  PRINT_STRING  : prints the 0-terminated text at DS:SI
  PTHIS         : prints the 0-terminated text written after the CALL
  CLEAR_SCREEN  : clears the screen

## Notes
  Macros are copied in at every use, so use F8 (step over) while debugging.
  The DEFINE_ lines must be where the CPU does not reach them: after RET.",
        example: Some(r#"include 'emu8086.inc'
org 100h
print 'Number: '
call scan_num     ; CX = number
printn ''
mov ax, cx
add ax, ax
print 'Double: '
call print_num    ; prints AX
ret
define_scan_num
define_print_num
define_print_num_uns
end
"#),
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
        example: Some(r#"org 100h
mov ax, 0B800h
mov es, ax
mov byte ptr es:[0], 'A'   ; first screen cell
mov byte ptr es:[1], 1Eh   ; yellow on blue
mov ax, 0040h
mov es, ax
mov bx, es:[13h]           ; BDA: memory size in KB
hlt
"#),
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

/// Lower-cases one char to exactly one char, so offsets stay valid.
/// The Turkish I/İ/ı/i are treated as the same letter.
fn fold(c: char) -> char {
    match c {
        'I' | 'İ' | 'ı' => 'i',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Char ranges of `word` in `text`: whole words if there are any, otherwise every occurrence.
fn find_word(text: &[char], word: &str) -> Vec<(usize, usize)> {
    let w: Vec<char> = word.chars().map(fold).collect();
    if w.is_empty() || w.len() > text.len() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    let mut i = 0;
    while i + w.len() <= text.len() {
        if text[i..i + w.len()] == w[..] {
            hits.push((i, i + w.len()));
            i += w.len();
        } else {
            i += 1;
        }
    }
    let edge = |c: Option<&char>| !c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let whole: Vec<_> = hits
        .iter()
        .copied()
        .filter(|&(s, e)| edge(s.checked_sub(1).and_then(|p| text.get(p))) && edge(text.get(e)))
        .collect();
    if whole.is_empty() { hits } else { whole }
}

/// Char ranges to highlight for `query`: the whole phrase, or its single words if it never occurs.
pub fn find_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().map(fold).collect();
    let mut hits = find_word(&chars, query.trim());
    if hits.is_empty() {
        hits = query.split_whitespace().flat_map(|w| find_word(&chars, w)).collect();
        hits.sort_unstable();
    }
    hits
}

/// Topics that match `query`, best first: title, then keywords, then body.
pub fn filter_help_topics(category: HelpCategory, query: &str) -> Vec<usize> {
    let fold_str = |s: &str| s.chars().map(fold).collect::<String>();
    let q = fold_str(query.trim());
    let is_word = |s: &str| s.split(|c: char| !c.is_alphanumeric()).any(|w| w == q);
    let mut found: Vec<(u8, usize)> = HELP_TOPICS
        .iter()
        .enumerate()
        .filter(|(_, t)| category == HelpCategory::All || t.category == category)
        .filter_map(|(idx, t)| {
            if q.is_empty() {
                return Some((0, idx));
            }
            let title = fold_str(&format!("{}\n{}", t.title, topic_title(idx)));
            let keywords = fold_str(t.keywords);
            let body = fold_str(&format!(
                "{}\n{}\n{}",
                t.body,
                topic_body(idx),
                topic_example(idx).unwrap_or("")
            ));
            let has = |w: &str| title.contains(w) || keywords.contains(w) || body.contains(w);
            let rank = if is_word(&title) {
                0
            } else if title.contains(&q) {
                1
            } else if is_word(&keywords) || (q.contains(' ') && keywords.contains(&q)) {
                2
            } else if has(&q) {
                3
            } else if q.split_whitespace().all(has) {
                4
            } else {
                return None;
            };
            Some((rank, idx))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, idx)| idx).collect()
}

/// How long search matches stay yellow.
const FLASH_MS: libc::c_uint = 2500;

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
    /// Char ranges of the search matches in the shown topic, and the current one.
    matches: RefCell<Vec<(usize, usize)>>,
    current_match: Cell<usize>,
    flash_timer: Cell<libc::c_uint>,
}

impl HelpWindow {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        let win = Win95Window::new(
            "help",
            "RetroProc Help & 8086 Reference",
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
            "RetroProc v{} Built-in Reference | Press F1 in Editor for context help",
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
            search_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_help_next_match,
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
            matches: RefCell::new(Vec::new()),
            current_match: Cell::new(0),
            flash_timer: Cell::new(0),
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

    pub unsafe fn open_lessons(&self) {
        *self.category.borrow_mut() = HelpCategory::Tutorials;
        set_entry_text(self.search_entry, "");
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
            let matches = find_matches(&full, &get_entry_text(self.search_entry));
            let mut status = crate::i18n::tf(
                "Showing {} ({}/{}) | Category: {}",
                &[
                    topic_title(topic_idx),
                    &(sel + 1).to_string(),
                    &count.to_string(),
                    topic.category.tag(),
                ],
            );
            if !matches.is_empty() {
                status.push_str(&crate::i18n::tf(
                    " | {} matches (Enter: next)",
                    &[&matches.len().to_string()],
                ));
            }
            set_label_text(self.status_lbl, &status);
            *self.matches.borrow_mut() = matches;
            self.current_match.set(0);
            self.flash_matches();
        } else {
            self.matches.borrow_mut().clear();
            self.flash_matches();
            set_text_view_text(
                self.doc_tv,
                &crate::i18n::t("No matching help topics found. Try clearing the search filter."),
            );
            gtk_widget_set_sensitive(self.btn_load_ex, GFALSE);
            set_label_text(self.status_lbl, "0 matching topics");
        }
    }
}

impl HelpWindow {
    /// Turns the matches yellow for a moment and scrolls to the current one.
    unsafe fn flash_matches(&self) {
        self.clear_flash();
        let buf = gtk_text_view_get_buffer(self.doc_tv);
        let matches = self.matches.borrow();
        let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
        for (i, &(from, to)) in matches.iter().enumerate() {
            gtk_text_buffer_get_iter_at_offset(buf, &mut s, from as libc::c_int);
            gtk_text_buffer_get_iter_at_offset(buf, &mut e, to as libc::c_int);
            let tag = if i == self.current_match.get() { "hit_current" } else { "hit" };
            gtk_text_buffer_apply_tag_by_name(buf, cstr(tag).as_ptr(), &s, &e);
        }
        let target = matches.get(self.current_match.get()).map_or(0, |m| m.0);
        gtk_text_buffer_get_iter_at_offset(buf, &mut s, target as libc::c_int);
        gtk_text_buffer_select_range(buf, &s, &s);
        // A mark, not an iter: GTK finishes this scroll after the new text is laid out.
        gtk_text_view_scroll_to_mark(
            self.doc_tv,
            gtk_text_buffer_get_insert(buf),
            0.1,
            GFALSE,
            0.0,
            0.0,
        );
        if !matches.is_empty() {
            self.flash_timer.set(g_timeout_add(FLASH_MS, on_flash_end, std::ptr::null_mut()));
        }
    }

    unsafe fn clear_flash(&self) {
        let timer = self.flash_timer.replace(0);
        if timer != 0 {
            g_source_remove(timer);
        }
        self.remove_flash_tags();
    }

    unsafe fn remove_flash_tags(&self) {
        let buf = gtk_text_view_get_buffer(self.doc_tv);
        let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
        gtk_text_buffer_get_start_iter(buf, &mut s);
        gtk_text_buffer_get_end_iter(buf, &mut e);
        for tag in ["hit", "hit_current"] {
            gtk_text_buffer_remove_tag_by_name(buf, cstr(tag).as_ptr(), &s, &e);
        }
    }
}

unsafe extern "C" fn on_flash_end(_data: gpointer) -> gboolean {
    with_app(|app| {
        app.help_win.flash_timer.set(0);
        app.help_win.remove_flash_tags();
    });
    GFALSE
}

/// Enter in the search box: flash again and move to the next match.
unsafe extern "C" fn on_help_next_match(_w: *mut GtkWidget, _data: gpointer) {
    with_app(|app| {
        let hw = &app.help_win;
        let count = hw.matches.borrow().len();
        if count > 0 {
            hw.current_match.set((hw.current_match.get() + 1) % count);
            hw.flash_matches();
        }
    });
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
    // Created last, so they win over the "code" background.
    for (name, color) in [("hit", "#FFFF00"), ("hit_current", "#FFC000")] {
        gtk_text_buffer_create_tag(
            buf,
            cstr(name).as_ptr(),
            c_bg.as_ptr(),
            cstr(color).as_ptr(),
            std::ptr::null::<libc::c_char>(),
        );
    }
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
    use super::{filter_help_topics, find_matches, HelpCategory, HELP_TOPICS};
    use crate::assembler::assemble;
    use crate::cpu::Cpu8086;
    use crate::gui::help_tr::HELP_TOPICS_TR;
    use crate::types::CpuStatus;

    #[test]
    fn matches_prefer_phrases_and_whole_words() {
        assert_eq!(find_matches("INT 21h, int 10h", "int 10H"), [(9, 16)]);
        assert_eq!(find_matches("string in AL", "in"), [(7, 9)]); // not the one in "string"
        assert_eq!(find_matches("string", "in"), [(3, 5)]);
        assert_eq!(find_matches("mov bx, ax", "ax mov"), [(0, 3), (8, 10)]);
        // İ lower-cases to two chars; offsets must not shift.
        assert_eq!(find_matches("İŞARETÇİ yığın YIĞIN", "yığın"), [(9, 14), (15, 20)]);
        assert!(find_matches("abc", "  ").is_empty());
    }

    #[test]
    fn title_matches_come_first() {
        for (q, title) in [("xlat", "CBW"), ("loop", "LOOP /"), ("daa", "DAA"), ("in", "PUSH")] {
            let found = filter_help_topics(HelpCategory::All, q);
            assert!(HELP_TOPICS[found[0]].title.starts_with(title), "{q}");
        }
    }

    /// Every example, in both languages, assembles, runs to the end and does what it says.
    #[test]
    fn examples_run_in_both_languages() {
        let code_only = |s: &str| {
            s.lines().map(|l| l.split(';').next().unwrap().trim_end().to_string()).collect::<Vec<_>>()
        };
        let run = |title: &str, src: &str| {
            let res = assemble(src);
            assert!(res.ok, "{title}: {:?}", res.errors);
            let mut cpu = Cpu8086::new();
            cpu.load_program(&res);
            cpu.mouse.buttons = 1;
            cpu.push_string(if title.starts_with("INT 16h") {
                "ab\u{1b}"
            } else if title.starts_with("9.") {
                "abZ1\r"
            } else {
                "407\r"
            });
            for _ in 0..200_000 {
                if matches!(cpu.status, CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey) {
                    break;
                }
                cpu.step();
            }
            assert_eq!(cpu.status, CpuStatus::Halted, "{title}: {:?}", cpu.error_message);
            cpu
        };
        let expected = [
            ("6. ", "1234"),
            ("7. ", "A5F0"),
            ("9. ", "ABZ1"),
            ("10. ", "12579"),
            ("12. ", "3"),
            ("CBW", "B"),
            ("DAA", "56"),
            ("CLC", "N"),
            ("JMP", "B"),
            ("INT 16h", "ab"),
            ("INT 21h Files", "SAVED"),
            ("Mouse", "!"),
            ("Writing Your Own", "!K"),
            ("File Templates", "Hello from EXE"),
            ("EQU", "***"),
            ("emu8086.inc", "Double: 814"),
        ];
        assert_eq!(HELP_TOPICS.len(), HELP_TOPICS_TR.len());
        for (t, tr) in HELP_TOPICS.iter().zip(HELP_TOPICS_TR) {
            let src = t.example.unwrap_or_else(|| panic!("{} has no example", t.title));
            let cpu = run(t.title, src);
            if let Some((_, out)) = expected.iter().find(|(p, _)| t.title.starts_with(p)) {
                let log = &cpu.screen.stdout_log;
                assert!(log.contains(out), "{}: {log:?}", t.title);
            }
            match t.title {
                s if s.starts_with("5. ") => assert_eq!(cpu.regs.cx & 0xFF, 178),
                s if s.starts_with("8. ") => assert_eq!(cpu.regs.bx, 407),
                s if s.starts_with("11. ") => {
                    assert_eq!(cpu.ram[0xB8000 + (12 * 80 + 37) * 2..][..4], [b'H', 0x1E, b'E', 0x1E])
                }
                s if s.starts_with("PUSH") => {
                    assert_eq!((cpu.regs.ax, cpu.regs.bx, cpu.regs.sp), (25, 0x1111, 0xFFFE))
                }
                s if s.starts_with("VGA") => {
                    let px = |x: usize, y: usize| cpu.ram[0xA0000 + y * 320 + x];
                    assert_eq!([px(9, 50), px(10, 50), px(109, 50), px(110, 50)], [0, 12, 12, 0]);
                    assert_eq!([px(10, 60), px(109, 60), px(110, 60)], [14, 14, 0]);
                }
                s if s.starts_with("1 MB") => {
                    assert_eq!((cpu.ram[0xB8000], cpu.regs.bx), (b'A', 640))
                }
                _ => {}
            }
            if let Some(tr_src) = tr.example {
                run(tr.title, tr_src);
                assert_eq!(code_only(src), code_only(tr_src), "{}", t.title);
            }
        }
    }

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
