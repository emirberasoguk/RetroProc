/// Clean-room emu8086.inc macro & DEFINE_* procedure library.
/// Matches emu8086 v4.08 calling conventions, register preservation, and known quirks
/// (e.g. DEFINE_PRINT_NUM calls PRINT_NUM_UNS; CLEAR_SCREEN preserves AX,BX,CX,DI,DS and leaves DX=0).
pub const EMU8086_INC_SOURCE: &str = r#"
PUTC MACRO char
    PUSH AX
    MOV AL, char
    MOV AH, 0Eh
    INT 10h
    POP AX
ENDM

PRINT MACRO sdat
    LOCAL next_char, s_dcl, printed, skip_dcl
    PUSH AX
    PUSH SI
    JMP skip_dcl
    s_dcl DB sdat, 0
skip_dcl:
    LEA SI, s_dcl
next_char:
    MOV AL, CS:[SI]
    CMP AL, 0
    JZ printed
    INC SI
    MOV AH, 0Eh
    INT 10h
    JMP next_char
printed:
    POP SI
    POP AX
ENDM

PRINTN MACRO sdat
    LOCAL next_char, s_dcl, printed, skip_dcl
    PUSH AX
    PUSH SI
    JMP skip_dcl
    s_dcl DB sdat, 13, 10, 0
skip_dcl:
    LEA SI, s_dcl
next_char:
    MOV AL, CS:[SI]
    CMP AL, 0
    JZ printed
    INC SI
    MOV AH, 0Eh
    INT 10h
    JMP next_char
printed:
    POP SI
    POP AX
ENDM

CURSOROFF MACRO
    PUSH AX
    PUSH CX
    MOV AH, 1
    MOV CH, 28h
    MOV CL, 09h
    INT 10h
    POP CX
    POP AX
ENDM

CURSORON MACRO
    PUSH AX
    PUSH CX
    MOV AH, 1
    MOV CH, 08h
    MOV CL, 09h
    INT 10h
    POP CX
    POP AX
ENDM

GOTOXY MACRO col, row
    PUSH AX
    PUSH BX
    PUSH DX
    MOV AH, 02h
    MOV DH, row
    MOV DL, col
    MOV BH, 0
    INT 10h
    POP DX
    POP BX
    POP AX
ENDM

DEFINE_PRINT_STRING MACRO
    LOCAL next_char, printed, skip_proc_print_string
    JMP skip_proc_print_string
PRINT_STRING PROC NEAR
    PUSH AX
    PUSH SI
next_char:
    MOV AL, [SI]
    CMP AL, 0
    JZ printed
    INC SI
    MOV AH, 0Eh
    INT 10h
    JMP next_char
printed:
    POP SI
    POP AX
    RET
PRINT_STRING ENDP
skip_proc_print_string:
ENDM

DEFINE_PTHIS MACRO
    LOCAL next_char, printed, temp1, skip_proc_pthis
    JMP skip_proc_pthis
PTHIS PROC NEAR
    MOV CS:temp1, SI
    POP SI
    PUSH AX
next_char:
    MOV AL, CS:[SI]
    INC SI
    CMP AL, 0
    JZ printed
    MOV AH, 0Eh
    INT 10h
    JMP next_char
printed:
    POP AX
    PUSH SI
    MOV SI, CS:temp1
    RET
temp1 DW ?
PTHIS ENDP
skip_proc_pthis:
ENDM

DEFINE_GET_STRING MACRO
    LOCAL wait_for_key, add_to_buffer, empty_buffer, exit, skip_proc_get_string
    JMP skip_proc_get_string
GET_STRING PROC NEAR
    PUSH AX
    PUSH CX
    PUSH DI
    PUSH DX
    MOV CX, 0
    CMP DX, 1
    JBE empty_buffer
    DEC DX
wait_for_key:
    MOV AH, 0
    INT 16h
    CMP AL, 13
    JZ exit
    CMP AL, 8
    JNE add_to_buffer
    JCXZ wait_for_key
    DEC CX
    DEC DI
    PUTC 8
    PUTC ' '
    PUTC 8
    JMP wait_for_key
add_to_buffer:
    CMP CX, DX
    JAE wait_for_key
    MOV [DI], AL
    INC DI
    INC CX
    MOV AH, 0Eh
    INT 10h
    JMP wait_for_key
exit:
    MOV BYTE PTR [DI], 0
empty_buffer:
    POP DX
    POP DI
    POP CX
    POP AX
    RET
GET_STRING ENDP
skip_proc_get_string:
ENDM

DEFINE_CLEAR_SCREEN MACRO
    LOCAL skip_proc_clear_screen
    JMP skip_proc_clear_screen
CLEAR_SCREEN PROC NEAR
    PUSH AX
    PUSH DS
    PUSH BX
    PUSH CX
    PUSH DI
    MOV AX, 40h
    MOV DS, AX
    MOV AH, 06h
    MOV AL, 0
    MOV BH, 07h
    MOV CH, 0
    MOV CL, 0
    MOV DI, 84h
    MOV DH, [DI]
    MOV DI, 4Ah
    MOV DL, [DI]
    DEC DL
    INT 10h
    MOV BH, 0
    MOV DL, 0
    MOV DH, 0
    MOV AH, 02h
    INT 10h
    POP DI
    POP CX
    POP BX
    POP DS
    POP AX
    RET
CLEAR_SCREEN ENDP
skip_proc_clear_screen:
ENDM

DEFINE_SCAN_NUM MACRO
    LOCAL make_minus, ten, next_digit, set_minus, too_big, backspace_checked, too_big2, stop_input, not_minus, skip_proc_scan_num, remove_not_digit, ok_AE_0, ok_digit, not_cr
    JMP skip_proc_scan_num
SCAN_NUM PROC NEAR
    PUSH DX
    PUSH AX
    PUSH SI
    MOV CX, 0
    MOV CS:make_minus, 0
next_digit:
    MOV AH, 00h
    INT 16h
    MOV AH, 0Eh
    INT 10h
    CMP AL, '-'
    JE set_minus
    CMP AL, 13
    JNE not_cr
    JMP stop_input
not_cr:
    CMP AL, 8
    JNE backspace_checked
    MOV DX, 0
    MOV AX, CX
    DIV CS:ten
    MOV CX, AX
    PUTC ' '
    PUTC 8
    JMP next_digit
backspace_checked:
    CMP AL, '0'
    JAE ok_AE_0
    JMP remove_not_digit
ok_AE_0:
    CMP AL, '9'
    JBE ok_digit
remove_not_digit:
    PUTC 8
    PUTC ' '
    PUTC 8
    JMP next_digit
ok_digit:
    PUSH AX
    MOV AX, CX
    MUL CS:ten
    MOV CX, AX
    POP AX
    CMP DX, 0
    JNE too_big
    SUB AL, 30h
    MOV AH, 0
    MOV DX, CX
    ADD CX, AX
    JC too_big2
    JMP next_digit
set_minus:
    MOV CS:make_minus, 1
    JMP next_digit
too_big2:
    MOV CX, DX
    MOV DX, 0
too_big:
    MOV AX, CX
    DIV CS:ten
    MOV CX, AX
    PUTC 8
    PUTC ' '
    PUTC 8
    JMP next_digit
stop_input:
    CMP CS:make_minus, 0
    JE not_minus
    NEG CX
not_minus:
    POP SI
    POP AX
    POP DX
    RET
make_minus DB ?
ten DW 10
SCAN_NUM ENDP
skip_proc_scan_num:
ENDM

DEFINE_PRINT_NUM MACRO
    LOCAL not_zero, positive, printed, skip_proc_print_num
    JMP skip_proc_print_num
PRINT_NUM PROC NEAR
    PUSH DX
    PUSH AX
    CMP AX, 0
    JNZ not_zero
    PUTC '0'
    JMP printed
not_zero:
    CMP AX, 0
    JNS positive
    NEG AX
    PUTC '-'
positive:
    CALL PRINT_NUM_UNS
printed:
    POP AX
    POP DX
    RET
PRINT_NUM ENDP
skip_proc_print_num:
ENDM

DEFINE_PRINT_NUM_UNS MACRO
    LOCAL begin_print, calc, skip, print_zero, end_print, ten, skip_proc_print_num_uns
    JMP skip_proc_print_num_uns
PRINT_NUM_UNS PROC NEAR
    PUSH AX
    PUSH BX
    PUSH CX
    PUSH DX
    MOV CX, 1
    MOV BX, 10000
    CMP AX, 0
    JZ print_zero
begin_print:
    CMP BX, 0
    JZ end_print
    CMP CX, 0
    JE calc
    CMP AX, BX
    JB skip
calc:
    MOV CX, 0
    MOV DX, 0
    DIV BX
    ADD AL, 30h
    PUTC AL
    MOV AX, DX
skip:
    PUSH AX
    MOV DX, 0
    MOV AX, BX
    DIV CS:ten
    MOV BX, AX
    POP AX
    JMP begin_print
print_zero:
    PUTC '0'
end_print:
    POP DX
    POP CX
    POP BX
    POP AX
    RET
ten DW 10
PRINT_NUM_UNS ENDP
skip_proc_print_num_uns:
ENDM
"#;
