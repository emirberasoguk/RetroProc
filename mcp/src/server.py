#!/usr/bin/env python3
"""emu8086 MCP Server — Zero-dependency Python 3.13 JSON-RPC 2.0 stdio MCP Server.

Provides full 8086/emu8086 execution, step-by-step register/flag tracing,
emu8086 v4.08 static linting, real Bottles emu8086.exe batch verification,
official documentation/interrupt/device/example lookup, 8086 reference & notes search,
automated lab exercise grading, and direct export to Bottles emu8086.
"""

from __future__ import annotations
import json
from pathlib import Path
import sys
from typing import Any, Dict, List

# Ensure local src directory is on sys.path
SRC_DIR = Path(__file__).resolve().parent
if str(SRC_DIR) not in sys.path:
    sys.path.insert(0, str(SRC_DIR))

from executor import Emulator8086
from knowledge import (
    assemble_with_real_emu8086,
    export_to_bottles,
    lookup_device,
    lookup_instruction,
    lookup_interrupt,
    search_course_notes,
    search_examples,
)
from linter import lint_source
from parser import AssemblyError, assemble


SERVER_INFO = {
    "name": "emu8086-mcp",
    "version": "1.0.0",
}

PROTOCOL_VERSION = "2024-11-05"


def _load_code(args: Dict[str, Any]) -> str:
    if args.get("code"):
        return str(args["code"])
    if args.get("file_path"):
        return Path(str(args["file_path"])).read_text(encoding="utf-8", errors="replace")
    raise ValueError("Provide either 'code' (inline .asm text) or 'file_path'.")


def tool_run(args: Dict[str, Any]) -> Dict[str, Any]:
    code = _load_code(args)
    stdin_text = str(args.get("stdin", ""))
    max_steps = int(args.get("max_steps", 100000))
    trace = bool(args.get("trace", False))
    trace_limit = int(args.get("trace_limit", 150))
    raw_ports = args.get("initial_ports") or {}
    initial_ports = {int(k): int(v) for k, v in raw_ports.items()} if isinstance(raw_ports, dict) else {}

    try:
        prog = assemble(code)
    except AssemblyError as exc:
        return {"ok": False, "stage": "assemble", "error": str(exc), "lint": lint_source(code)}

    emu = Emulator8086(
        prog,
        stdin_text=stdin_text,
        initial_ports=initial_ports,
        max_steps=max_steps,
        trace=trace,
        trace_limit=trace_limit,
    )
    return emu.run()


def tool_step_trace(args: Dict[str, Any]) -> Dict[str, Any]:
    args2 = dict(args)
    args2["trace"] = True
    args2["trace_limit"] = int(args.get("max_trace_steps", 80))
    args2["max_steps"] = int(args.get("max_steps", 5000))
    return tool_run(args2)


def tool_lint(args: Dict[str, Any]) -> Dict[str, Any]:
    code = _load_code(args)
    return lint_source(code)


def tool_assemble_real(args: Dict[str, Any]) -> Dict[str, Any]:
    code = _load_code(args)
    filename = str(args.get("filename", "mcp_verify.asm"))
    return assemble_with_real_emu8086(code, filename=filename)


def tool_grade_exercise(args: Dict[str, Any]) -> Dict[str, Any]:
    code = _load_code(args)
    tests: List[Dict[str, Any]] = args.get("tests") or []
    if not tests:
        return {"ok": False, "error": "Provide a non-empty 'tests' array."}

    lint_res = lint_source(code)
    try:
        prog = assemble(code)
    except AssemblyError as exc:
        return {"ok": False, "passed": 0, "total": len(tests), "assemble_error": str(exc), "lint": lint_res}

    results = []
    passed = 0
    for idx, t in enumerate(tests, start=1):
        stdin_text = str(t.get("stdin", ""))
        raw_ports = t.get("initial_ports") or {}
        initial_ports = {int(k): int(v) for k, v in raw_ports.items()}
        emu = Emulator8086(prog, stdin_text=stdin_text, initial_ports=initial_ports, max_steps=int(t.get("max_steps", 100000)))
        out = emu.run()
        failures: List[str] = []

        if not out["ok"]:
            failures.append(f"Runtime error: {out.get('error')}")
        if "expect_stdout_contains" in t:
            needle = str(t["expect_stdout_contains"])
            if needle not in out["stdout"]:
                failures.append(f"Expected stdout to contain {needle!r}, got {out['stdout']!r}")
        if "expect_stdout_exact" in t:
            exp = str(t["expect_stdout_exact"]).strip()
            got = out["stdout"].strip()
            if got != exp:
                failures.append(f"Expected stdout {exp!r}, got {got!r}")
        if "expect_regs" in t and isinstance(t["expect_regs"], dict):
            for rname, rval in t["expect_regs"].items():
                rn = rname.upper()
                actual = emu.cpu.get_reg(rn)
                if actual != int(rval):
                    failures.append(f"Expected {rn}={int(rval)} ({int(rval):X}h), got {actual} ({actual:X}h)")
        if "expect_vars" in t and isinstance(t["expect_vars"], dict):
            for vname, expected_val in t["expect_vars"].items():
                vinfo = out["variables"].get(vname)
                if vinfo is None:
                    # case-insensitive lookup
                    for k, v in out["variables"].items():
                        if k.upper() == vname.upper():
                            vinfo = v
                            break
                if vinfo is None:
                    failures.append(f"Variable '{vname}' not found")
                else:
                    actual_list = vinfo.get("bytes") if vinfo["type"] == "DB" else vinfo.get("words_unsigned")
                    if isinstance(expected_val, list):
                        if actual_list[: len(expected_val)] != expected_val:
                            failures.append(f"Expected {vname}={expected_val}, got {actual_list[:len(expected_val)]}")
                    elif isinstance(expected_val, str):
                        if expected_val not in vinfo.get("ascii", ""):
                            failures.append(f"Expected {vname} ascii to contain {expected_val!r}, got {vinfo.get('ascii')!r}")
                    else:
                        if not actual_list or actual_list[0] != int(expected_val):
                            failures.append(f"Expected {vname}[0]={expected_val}, got {actual_list[0] if actual_list else None}")
        if "expect_led" in t:
            led = out["devices"].get("led_display_port_199", {}).get("last_value")
            if led != int(t["expect_led"]):
                failures.append(f"Expected LED port 199 = {t['expect_led']}, got {led}")

        ok = len(failures) == 0
        if ok:
            passed += 1
        results.append({
            "test": t.get("name", f"Case {idx}"),
            "passed": ok,
            "failures": failures,
            "stdout": out["stdout"],
            "steps": out["steps"],
        })

    return {
        "ok": passed == len(tests),
        "passed": passed,
        "total": len(tests),
        "score_pct": round(100.0 * passed / len(tests), 1),
        "results": results,
        "lint_warnings": lint_res["warnings"],
    }


TOOLS: List[Dict[str, Any]] = [
    {
        "name": "emu8086_run",
        "description": "Assemble and run 8086/emu8086 assembly code (COM or EXE, with emu8086.inc, INT 21h/10h/16h, and virtual devices LED/Traffic/Stepper/Thermometer/Printer/Robot/Emulation_Kit). Returns stdout, registers, flags, variables, stack, and device states.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "code": {"type": "string", "description": "Inline 8086 assembly source code."},
                "file_path": {"type": "string", "description": "Path to a .asm file (alternative to code)."},
                "stdin": {"type": "string", "description": "Simulated keyboard input (use \\n for Enter)."},
                "initial_ports": {"type": "object", "description": "Optional initial I/O port values, e.g. {\"125\": 20} for thermometer."},
                "max_steps": {"type": "integer", "default": 100000},
                "trace": {"type": "boolean", "default": False, "description": "Include per-instruction delta trace."},
                "trace_limit": {"type": "integer", "default": 150},
            },
        },
    },
    {
        "name": "emu8086_step_trace",
        "description": "Execute 8086 assembly with a detailed step-by-step trace showing exact register and flag (CF/ZF/SF/OF/PF/AF) changes after every instruction. Ideal for teaching, dry-running, and debugging.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "code": {"type": "string"},
                "file_path": {"type": "string"},
                "stdin": {"type": "string"},
                "max_trace_steps": {"type": "integer", "default": 80},
            },
        },
    },
    {
        "name": "emu8086_lint",
        "description": "Static analyzer tuned specifically for emu8086 v4.08 syntax quirks and common 8086 assembly pitfalls (illegal MOV DS/@DATA, mem-to-mem, invalid [reg], 8-bit PUSH, missing DEFINE_PRINT_NUM_UNS, stale DX/AH before DIV, missing '$' in INT 21h/09h, PUSH OFFSET sign-ext bug).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "code": {"type": "string"},
                "file_path": {"type": "string"},
            },
        },
    },
    {
        "name": "emu8086_assemble_real",
        "description": "Assemble .asm source using the REAL emu8086.exe v4.08 inside Bottles (`emu8086 /a`) to verify 100% authentic emu8086 compiler compatibility and inspect the real .list, .symbol, and _emu8086_log.txt output.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "code": {"type": "string"},
                "file_path": {"type": "string"},
                "filename": {"type": "string", "default": "mcp_verify.asm"},
            },
        },
    },
    {
        "name": "emu8086_lookup_instruction",
        "description": "Look up any 8086 instruction in the official emu8086 v4.08 documentation (syntax, algorithm, affected flags, examples).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "mnemonic": {"type": "string", "description": "8086 instruction mnemonic, e.g. MUL, IDIV, LEA, SCASB, RCL, XLATB."},
            },
            "required": ["mnemonic"],
        },
    },
    {
        "name": "emu8086_lookup_interrupt",
        "description": "Look up BIOS/DOS/Mouse interrupt specifications in the official emu8086 documentation (e.g. INT 21h AH=09h, INT 10h AH=02h, INT 16h AH=00h, INT 33h).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "interrupt": {"type": "string", "description": "Interrupt number, e.g. '21h', '10h', '16h', '33h'."},
                "ah": {"type": "string", "description": "Optional AH function code, e.g. '09h', '0Ah', '4Ch'."},
            },
            "required": ["interrupt"],
        },
    },
    {
        "name": "emu8086_lookup_device",
        "description": "Get exact port numbers, bit layouts, handshake protocols, and starter code for emu8086 virtual devices (led_display, traffic_lights, stepper_motor, thermometer, printer, robot, simple, emulation_kit, or 'all').",
        "inputSchema": {
            "type": "object",
            "properties": {
                "device": {"type": "string", "default": "all"},
            },
        },
    },
    {
        "name": "emu8086_search_examples",
        "description": "Search and read the 84 official emu8086 .asm examples and emu8086.inc inside Bottles.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Keyword or exact filename (e.g. 'palindrome', 'sort', 'emu8086.inc', 'traffic_lights.asm')."},
                "include_code": {"type": "boolean", "default": False},
                "limit": {"type": "integer", "default": 8},
            },
            "required": ["query"],
        },
    },
    {
        "name": "emu8086_search_course",
        "description": "Search bundled 8086/emu8086 technical reference notes and optional local study notes (configured via RETROPROC_NOTES_DIR).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Topic or Turkish/English keyword, e.g. 'SCASB', 'PROSEDUR', 'INT 16h', 'XLATB', 'flag'."},
                "limit": {"type": "integer", "default": 6},
            },
            "required": ["query"],
        },
    },
    {
        "name": "emu8086_grade_exercise",
        "description": "Grade a student's 8086 .asm solution against automated test cases checking stdout, register values, memory variables, and virtual I/O devices.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "code": {"type": "string"},
                "file_path": {"type": "string"},
                "tests": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "stdin": {"type": "string"},
                            "initial_ports": {"type": "object"},
                            "expect_stdout_contains": {"type": "string"},
                            "expect_stdout_exact": {"type": "string"},
                            "expect_regs": {"type": "object"},
                            "expect_vars": {"type": "object"},
                            "expect_led": {"type": "integer"},
                        },
                    },
                },
            },
            "required": ["tests"],
        },
    },
    {
        "name": "emu8086_export_to_bottles",
        "description": "Save an .asm file directly into Bottles C:\\emu8086\\MySource\\ (CRLF formatted) so you can open and emulate it immediately in the emu8086 GUI.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "code": {"type": "string"},
                "file_path": {"type": "string"},
                "filename": {"type": "string", "description": "Output filename, e.g. lab1_sum.asm"},
                "subfolder": {"type": "string", "default": "MySource"},
            },
            "required": ["filename"],
        },
    },
]


def dispatch_tool(name: str, args: Dict[str, Any]) -> Any:
    if name == "emu8086_run":
        return tool_run(args)
    if name == "emu8086_step_trace":
        return tool_step_trace(args)
    if name == "emu8086_lint":
        return tool_lint(args)
    if name == "emu8086_assemble_real":
        return tool_assemble_real(args)
    if name == "emu8086_lookup_instruction":
        return lookup_instruction(str(args.get("mnemonic", "")))
    if name == "emu8086_lookup_interrupt":
        return lookup_interrupt(str(args.get("interrupt", "")), args.get("ah"))
    if name == "emu8086_lookup_device":
        return lookup_device(str(args.get("device", "all")))
    if name == "emu8086_search_examples":
        return search_examples(str(args.get("query", "")), bool(args.get("include_code", False)), int(args.get("limit", 8)))
    if name == "emu8086_search_course":
        return search_course_notes(str(args.get("query", "")), int(args.get("limit", 6)))
    if name == "emu8086_grade_exercise":
        return tool_grade_exercise(args)
    if name == "emu8086_export_to_bottles":
        code = _load_code(args)
        return export_to_bottles(code, str(args["filename"]), str(args.get("subfolder", "MySource")))
    raise ValueError(f"Unknown tool: {name}")


def _send(obj: Dict[str, Any]) -> None:
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def main() -> None:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except json.JSONDecodeError:
            continue

        req_id = req.get("id")
        method = req.get("method", "")
        params = req.get("params") or {}

        # Notifications have no id
        if req_id is None:
            continue

        try:
            if method == "initialize":
                result = {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {"tools": {}},
                    "serverInfo": SERVER_INFO,
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                tname = params.get("name", "")
                targs = params.get("arguments") or {}
                out = dispatch_tool(tname, targs)
                result = {
                    "content": [{"type": "text", "text": json.dumps(out, ensure_ascii=False, indent=2)}],
                    "isError": False,
                }
            else:
                _send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}})
                continue

            _send({"jsonrpc": "2.0", "id": req_id, "result": result})
        except Exception as exc:
            if method == "tools/call":
                _send({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "content": [{"type": "text", "text": json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False)}],
                        "isError": True,
                    },
                })
            else:
                _send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32603, "message": str(exc)}})


if __name__ == "__main__":
    main()
