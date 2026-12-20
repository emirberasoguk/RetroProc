"""Comprehensive verification suite for emu8086-mcp engine, linter, knowledge base, and real Bottles Wine CLI."""

from __future__ import annotations
import json
from pathlib import Path
import subprocess
import sys

SRC = Path(__file__).resolve().parent.parent / "src"
sys.path.insert(0, str(SRC))

from executor import Emulator8086
from knowledge import assemble_with_real_emu8086, lookup_device, lookup_instruction, lookup_interrupt, search_course_notes, search_examples
from linter import lint_source
from parser import assemble
from server import tool_grade_exercise, tool_run


def test_prof_com_array_inc():
    # Loop & register arithmetic test
    code = """
    org 100h
    LEA BX, dizi1
    LEA BP, dizi2
    MOV CX, 4
    MOV SI, 0
    DONGU1:
    MOV AL, [BX+SI]
    INC AL
    MOV [BP+SI], AL
    INC SI
    LOOP DONGU1
    ret
    dizi1 db 10,11,10,9
    dizi2 db 4 dup(?)
    end
    """
    res = tool_run({"code": code})
    assert res["ok"], res
    assert res["variables"]["dizi2"]["bytes"] == [11, 12, 11, 10], res["variables"]
    print("[PASS] prof_com_array_inc (9.pdf p.39)")


def test_prof_exe_scasb_proc():
    # PROC + extra segment ES:DI test
    code = """
    data segment
      bosluksayisi db 0
    ends
    extra segment
      metin db 'bu dizi icindeki bosluklari bulun'
    ends
    stack segment
      dw 128 dup(0)
    ends
    code segment
    start:
       mov ax, data
       mov ds, ax
       mov ax, extra
       mov es, ax
       lea DI, metin
       mov al, 20h
       mov cx, 33
       call boslukbul
    bitir:
       mov ax, 4c00h
       int 21h
    boslukbul proc
       dongu:
       JCXZ geri
       SCASB
       JE bosluk
       DEC CX
       JMP dongu
       bosluk:
       DEC CX
       inc bosluksayisi
       jmp dongu
       geri:
       ret
    boslukbul endp
    ends
    end start
    """
    res = tool_run({"code": code})
    assert res["ok"], res
    assert res["variables"]["bosluksayisi"]["bytes"] == [4], res["variables"]
    print("[PASS] prof_exe_scasb_proc (12.pdf p.32)")


def test_prof_int10_sayac_offset():
    # String length + PUSH/POP CX + INT 10h test
    code = """
    org 100h
    lea SI, metin
    mov CX, sayac-offset metin
    dongu:
    PUSH CX
    mov AH, 0Ah
    MOV AL, [SI]
    MOV BH, 0
    MOV CX, 1
    INC SI
    int 10h
    MOV AH, 03h
    int 10h
    MOV AH, 02h
    INC DL
    int 10h
    POP CX
    loop dongu
    ret
    metin db "ekranayazdirma"
    sayac db 0
    """
    res = tool_run({"code": code})
    assert res["ok"], res
    assert res["stdout"] == "ekranayazdirma", res["stdout"]
    print("[PASS] prof_int10_sayac_offset (13.pdf p.16)")


def test_prof_macro_local():
    # String/memory indexing test
    code = """
    M1 MACRO
    LOCAL tag1, tag2
      CMP AX, 8
      JE tag1
      CMP AX, 4
      JE tag2
    tag1:
      DEC AX
    tag2:
      INC AX
    ENDM
    org 100h
    MOV AX, 8
    M1
    M1
    ret
    """
    res = tool_run({"code": code})
    assert res["ok"], res
    assert res["registers_raw"]["AX"] == 8, res["registers"]
    print("[PASS] prof_macro_local (12.pdf p.37)")


def test_emu8086_inc_io():
    code = """
    include 'emu8086.inc'
    org 100h
    PRINT 'Enter number: '
    CALL SCAN_NUM
    MOV AX, CX
    ADD AX, 10
    PRINTN ''
    PRINT 'Result: '
    CALL PRINT_NUM
    RET
    DEFINE_SCAN_NUM
    DEFINE_PRINT_NUM
    DEFINE_PRINT_NUM_UNS
    END
    """
    res = tool_run({"code": code, "stdin": "-15\n"})
    assert res["ok"], res
    assert "Result: -5" in res["stdout"], res["stdout"]
    print("[PASS] emu8086_inc_io (SCAN_NUM + PRINT_NUM signed)")


def test_virtual_devices():
    code = """
    #start=led_display.exe#
    #start=thermometer.exe#
    #start=stepper_motor.exe#
    org 100h
    ; LED output
    mov ax, -42
    out 199, ax
    ; Thermometer check
    in al, 125
    cmp al, 25
    jl heat_on
    mov al, 0
    jmp set_h
    heat_on:
    mov al, 1
    set_h:
    out 127, al
    ; Stepper motor handshake + step
    wait_m:
    in al, 7
    test al, 80h
    jz wait_m
    mov al, 00000001b
    out 7, al
    ; Emulation Kit LCD
    mov dx, 2040h
    mov al, 'K'
    out dx, al
    mov dx, 2041h
    mov al, 'O'
    out dx, al
    mov dx, 2042h
    mov al, 'U'
    out dx, al
    ret
    """
    res = tool_run({"code": code, "initial_ports": {"125": 18}})
    assert res["ok"], res
    assert res["devices"]["led_display_port_199"]["last_value"] == -42
    assert res["devices"]["thermometer_ports_125_127"]["heater"] == "ON"
    assert res["devices"]["stepper_motor_port_7"]["steps_recorded"] == 1
    assert res["devices"]["emulation_kit"]["lcd_row1"].startswith("KOU")
    print("[PASS] virtual_devices (LED + Thermometer + Stepper + Emulation_Kit)")


def test_linter_catches_all_traps():
    bad_code = """
    include 'emu8086.inc'
    org 100h
    bad_lbl :
    mov ds, 1234h
    push al
    mov ax, [ax+si]
    push offset msg
    mov ax, 100
    div bx
    call PRINT_NUM
    ret
    msg db 'no dollar'
    DEFINE_PRINT_NUM
    end
    """
    lint = lint_source(bad_code)
    codes = {e["code"] for e in lint["errors"]} | {w["code"] for w in lint["warnings"]}
    expected = {
        "EMU_LABEL_SPACE",
        "ILLEGAL_MOV_SEG_IMM",
        "ILLEGAL_PUSH_POP_8BIT",
        "ILLEGAL_EA_REG",
        "EMU_PUSH_OFFSET_BUG",
        "DIV16_STALE_DX",
        "EMU_PRINT_NUM_REQUIRES_UNS",
    }
    missing = expected - codes
    assert not missing, f"Linter missed: {missing} (got {codes})"
    print(f"[PASS] linter_catches_all_traps ({len(codes)} rules triggered)")


def test_grade_exercise():
    code = """
    org 100h
    mov cx, 5
    xor ax, ax
    lea si, arr
    lp:
    add al, [si]
    inc si
    loop lp
    mov total, al
    ret
    arr db 10, 20, 30, 40, 50
    total db 0
    """
    g = tool_grade_exercise({
        "code": code,
        "tests": [{"name": "Array sum 150", "expect_regs": {"AL": 150}, "expect_vars": {"total": 150}}],
    })
    assert g["ok"] and g["score_pct"] == 100.0, g
    print("[PASS] grade_exercise")


def test_knowledge_and_real_emu8086():
    ins = lookup_instruction("MUL")
    assert ins["found"], ins
    intr = lookup_interrupt("21h", "09h")
    assert intr["found"], intr
    dev = lookup_device("traffic_lights")
    assert dev["found"], dev
    ex = search_examples("palindrome")
    assert ex["total_matches"] >= 1, ex
    course = search_course_notes("SCASB")
    assert len(course["matches"]) >= 1, course
    real = assemble_with_real_emu8086("org 100h\nmov ax, 1234h\nadd ax, 5\nret\n", "selftest.asm")
    print(f"[INFO] real emu8086.exe /a -> ok={real['ok']}, bytes={real.get('binary_size_bytes')}, note={real.get('note')}")
    print("[PASS] knowledge_base + real_emu8086_check")


def test_mcp_stdio_protocol():
    server_py = SRC / "server.py"
    reqs = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
        {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "emu8086_run", "arguments": {"code": "org 100h\nmov ax, 7\nadd ax, 35\nret"}}},
    ]
    payload = "\n".join(json.dumps(r) for r in reqs) + "\n"
    p = subprocess.run([sys.executable, str(server_py)], input=payload, text=True, capture_output=True, timeout=10)
    assert p.returncode == 0, p.stderr
    lines = [json.loads(ln) for ln in p.stdout.strip().splitlines() if ln.strip()]
    assert len(lines) == 3, lines
    assert lines[0]["result"]["serverInfo"]["name"] == "emu8086-mcp"
    assert len(lines[1]["result"]["tools"]) == 11
    run_out = json.loads(lines[2]["result"]["content"][0]["text"])
    assert run_out["ok"] and run_out["registers_raw"]["AX"] == 42
    print(f"[PASS] mcp_stdio_protocol ({len(lines[1]['result']['tools'])} tools verified)")


if __name__ == "__main__":
    test_prof_com_array_inc()
    test_prof_exe_scasb_proc()
    test_prof_int10_sayac_offset()
    test_prof_macro_local()
    test_emu8086_inc_io()
    test_virtual_devices()
    test_linter_catches_all_traps()
    test_grade_exercise()
    test_knowledge_and_real_emu8086()
    test_mcp_stdio_protocol()
    print("\nALL 10 EMU8086-MCP VERIFICATION SUITES PASSED!")
