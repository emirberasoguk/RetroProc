"""Static Linter tuned for emu8086 v4.08 syntax quirks and common 8086 assembly traps."""

from __future__ import annotations
import re
from typing import Any, Dict, List, Tuple

from cpu import REG8_NAMES, REG16_NAMES, SEG_NAMES
from parser import AssembledProgram, AssemblyError, assemble, strip_comment


def lint_source(source: str) -> Dict[str, Any]:
    """Run comprehensive emu8086 v4.08 static checks and return errors, warnings, and exam tips."""
    errors: List[Dict[str, Any]] = []
    warnings: List[Dict[str, Any]] = []
    tips: List[Dict[str, Any]] = []

    raw_lines = source.splitlines()

    # Track structural balances
    proc_stack: List[Tuple[str, int]] = []
    macro_stack: List[Tuple[str, int]] = []
    seg_depth = 0
    has_ds_init = False
    has_es_init = False
    has_extra_seg = False
    has_string_es_op = False
    has_termination = False
    uses_inc_macro = False
    has_inc_emu8086 = False
    defined_helpers = set()
    called_helpers = []

    for idx, raw in enumerate(raw_lines, start=1):
        c = strip_comment(raw).strip()
        if not c:
            continue
        cu = c.upper()

        # Check emu8086 label-space trap: `label :` (space before colon)
        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*\s+:", c):
            errors.append({
                "line": idx,
                "code": "EMU_LABEL_SPACE",
                "message": f"Space before ':' in label (`{c.split(':')[0]}:`). emu8086 v4.08 rejects spaces before label colons.",
            })

        if re.match(r"^INCLUDE\s+['\"]?emu8086\.inc['\"]?", c, flags=re.IGNORECASE):
            has_inc_emu8086 = True

        for dmacro, helper in [
            ("DEFINE_SCAN_NUM", "SCAN_NUM"),
            ("DEFINE_PRINT_NUM", "PRINT_NUM"),
            ("DEFINE_PRINT_NUM_UNS", "PRINT_NUM_UNS"),
            ("DEFINE_PRINT_STRING", "PRINT_STRING"),
            ("DEFINE_PTHIS", "PTHIS"),
            ("DEFINE_GET_STRING", "GET_STRING"),
            ("DEFINE_CLEAR_SCREEN", "CLEAR_SCREEN"),
        ]:
            if cu == dmacro:
                defined_helpers.add(helper)

        if re.match(r"^(PUTC|PRINT|PRINTN|GOTOXY|CURSOROFF|CURSORON)\b", cu):
            uses_inc_macro = True

        # Structural tracking
        pm = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+PROC\b", c, flags=re.IGNORECASE)
        if pm:
            proc_stack.append((pm.group(1), idx))
        elif re.match(r"^(?:[A-Za-z_][A-Za-z0-9_]*\s+)?ENDP\b", c, flags=re.IGNORECASE):
            if proc_stack:
                proc_stack.pop()
            else:
                errors.append({"line": idx, "code": "UNMATCHED_ENDP", "message": "ENDP without matching PROC."})

        mm = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+MACRO\b", c, flags=re.IGNORECASE)
        if mm:
            macro_stack.append((mm.group(1), idx))
        elif re.match(r"^(?:[A-Za-z_][A-Za-z0-9_]*\s+)?ENDM\b", c, flags=re.IGNORECASE):
            if macro_stack:
                macro_stack.pop()
            else:
                errors.append({"line": idx, "code": "UNMATCHED_ENDM", "message": "ENDM without matching MACRO."})

        sm = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+SEGMENT\b", c, flags=re.IGNORECASE)
        if sm:
            seg_depth += 1
            if "EXTRA" in sm.group(1).upper():
                has_extra_seg = True
        elif re.match(r"^(?:[A-Za-z_][A-Za-z0-9_]*\s+)?ENDS\b", c, flags=re.IGNORECASE):
            seg_depth -= 1

        # Segment initialization detection
        if re.search(r"\bMOV\s+DS\s*,", cu):
            has_ds_init = True
        if re.search(r"\bMOV\s+ES\s*,", cu):
            has_es_init = True
        if re.search(r"\b(MOVSB|MOVSW|STOSB|STOSW|CMPSB|CMPSW|SCASB|SCASW)\b", cu):
            has_string_es_op = True

        # Termination check
        if re.search(r"\b(RET|RETN|HLT|\.EXIT)\b", cu) or re.search(r"\bINT\s+(20H|21H)\b", cu):
            has_termination = True

        # emu8086 PUSH OFFSET quirk (0080h..00FFh sign-extension bug)
        if re.search(r"\bPUSH\s+OFFSET\b", cu):
            warnings.append({
                "line": idx,
                "code": "EMU_PUSH_OFFSET_BUG",
                "message": "emu8086 v4.08 bug: `PUSH OFFSET var` sign-extends offsets in 0080h..00FFh to FFxxh! Use `LEA AX, var` then `PUSH AX`.",
            })

        # Immediate-to-segment MOV
        if re.search(r"\bMOV\s+(DS|ES|SS|CS)\s*,\s*(?:[0-9]|@DATA\b|OFFSET\b)", cu):
            errors.append({
                "line": idx,
                "code": "ILLEGAL_MOV_SEG_IMM",
                "message": "Cannot MOV immediate or @DATA directly into a segment register. Use `MOV AX, ...` then `MOV DS, AX`.",
            })
        if re.search(r"\bMOV\s+CS\s*,", cu) or re.search(r"\bPOP\s+CS\b", cu):
            errors.append({
                "line": idx,
                "code": "ILLEGAL_CS_WRITE",
                "message": "Cannot directly write to CS (`MOV CS, ...` or `POP CS`).",
            })

        # 8-bit PUSH/POP
        m_p8 = re.search(r"\b(PUSH|POP)\s+(AL|AH|BL|BH|CL|CH|DL|DH)\b", cu)
        if m_p8:
            errors.append({
                "line": idx,
                "code": "ILLEGAL_PUSH_POP_8BIT",
                "message": f"8086 `{m_p8.group(1)}` requires a 16-bit register/memory operand, not `{m_p8.group(2)}`.",
            })

        # Illegal bracket addressing registers (AX, CX, DX, SP, or BX+BP, SI+DI)
        for bm in re.finditer(r"\[([^\]]+)\]", cu):
            inside = bm.group(1)
            toks = set(re.findall(r"[A-Z0-9_]+", inside))
            bad_regs = toks & {"AX", "CX", "DX", "SP", "AL", "AH", "BL", "BH", "CL", "CH", "DL", "DH"}
            if bad_regs:
                errors.append({
                    "line": idx,
                    "code": "ILLEGAL_EA_REG",
                    "message": f"Illegal 8086 addressing register(s) {sorted(bad_regs)} inside `[{inside}]`. Only BX, BP, SI, DI are valid!",
                })
            if "BX" in toks and "BP" in toks:
                errors.append({
                    "line": idx,
                    "code": "ILLEGAL_BX_BP",
                    "message": f"Cannot combine two base registers `BX + BP` inside `[{inside}]`.",
                })
            if "SI" in toks and "DI" in toks:
                errors.append({
                    "line": idx,
                    "code": "ILLEGAL_SI_DI",
                    "message": f"Cannot combine two index registers `SI + DI` inside `[{inside}]`.",
                })

        # Shift/Rotate with immediate > 1 (80186 extension in emu8086, exam trap on strict 8086!)
        m_sh = re.match(r"^(?:[A-Za-z_][A-Za-z0-9_]*:\s*)?(SHL|SAL|SHR|SAR|ROL|ROR|RCL|RCR)\s+[^,]+,\s*(\d+)$", c, flags=re.IGNORECASE)
        if m_sh and int(m_sh.group(2)) > 1:
            tips.append({
                "line": idx,
                "code": "SHIFT_IMM_80186",
                "message": f"`{m_sh.group(1)} ..., {m_sh.group(2)}` works in emu8086 (auto-expanded to {m_sh.group(2)}x 1-bit shifts), but strict 8086 exam questions expect `MOV CL, {m_sh.group(2)}` + `{m_sh.group(1)} ..., CL`.",
            })

        # Immediate to MUL / DIV
        m_md = re.match(r"^(?:[A-Za-z_][A-Za-z0-9_]*:\s*)?(MUL|IMUL|DIV|IDIV)\s+([0-9][0-9A-Fa-fHhBb]*)$", c, flags=re.IGNORECASE)
        if m_md:
            errors.append({
                "line": idx,
                "code": "ILLEGAL_MULDIV_IMM",
                "message": f"8086 `{m_md.group(1)}` cannot take an immediate operand `{m_md.group(2)}`. Move it to a register (e.g. BL/BX) first.",
            })

        # emu8086 DIV [mem] silent BYTE PTR quirk
        if re.match(r"^(?:[A-Za-z_][A-Za-z0-9_]*:\s*)?(DIV|IDIV)\s+\[", c, flags=re.IGNORECASE) and not re.search(r"\b(BYTE|WORD)\s+PTR\b", cu):
            warnings.append({
                "line": idx,
                "code": "EMU_DIV_MEM_SIZE",
                "message": "emu8086 silently defaults `DIV [addr]` to BYTE PTR (8-bit). Specify `BYTE PTR` or `WORD PTR` explicitly if dividing by a 16-bit memory value.",
            })

    # Try assembling with our parser for semantic checks
    prog: AssembledProgram | None = None
    try:
        prog = assemble(source)
    except AssemblyError as exc:
        errors.append({"line": exc.line, "code": "PARSE_ERROR", "message": str(exc)})

    if prog is not None:
        # Check undefined jump/call labels and helper declarations
        jump_ops = {
            "JMP", "JE", "JZ", "JNE", "JNZ", "JA", "JNBE", "JAE", "JNB", "JNC",
            "JB", "JNAE", "JC", "JBE", "JNA", "JG", "JNLE", "JGE", "JNL", "JL",
            "JNGE", "JLE", "JNG", "JO", "JNO", "JS", "JNS", "JP", "JPE", "JNP",
            "JPO", "JCXZ", "LOOP", "LOOPE", "LOOPZ", "LOOPNE", "LOOPNZ", "CALL",
        }
        builtin_helpers = {"SCAN_NUM", "PRINT_NUM", "PRINT_NUM_UNS", "PRINT_STRING", "PTHIS", "GET_STRING", "CLEAR_SCREEN"}

        for ins in prog.instructions:
            if ins.mnemonic in jump_ops and ins.operands:
                target = re.sub(r"^(?:SHORT|NEAR\s+PTR|NEAR|FAR\s+PTR|FAR)\s+", "", ins.operands[0], flags=re.IGNORECASE).strip().upper()
                if ins.mnemonic == "CALL" and target in builtin_helpers:
                    called_helpers.append((target, ins.line))
                    if target not in prog.defined_helpers and target not in prog.labels:
                        errors.append({
                            "line": ins.line,
                            "code": "MISSING_DEFINE_MACRO",
                            "message": f"`CALL {target}` requires `DEFINE_{target}` at the bottom of the file (before END) and `include 'emu8086.inc'`.",
                        })
                elif target not in prog.labels and target not in REG16_NAMES and "[" not in target:
                    errors.append({
                        "line": ins.line,
                        "code": "UNDEFINED_LABEL",
                        "message": f"Target label `{ins.operands[0]}` is not defined anywhere in the program.",
                    })

            # Memory-to-memory check on 2-operand ops
            if ins.mnemonic in ("MOV", "ADD", "ADC", "SUB", "SBB", "CMP", "AND", "OR", "XOR", "TEST", "XCHG") and len(ins.operands) == 2:
                o0 = ins.operands[0].strip().upper()
                o1 = ins.operands[1].strip().upper()
                is_mem0 = "[" in o0 or o0 in prog.variables
                is_mem1 = "[" in o1 or o1 in prog.variables
                if is_mem0 and is_mem1:
                    errors.append({
                        "line": ins.line,
                        "code": "MEM_TO_MEM",
                        "message": f"Illegal 8086 memory-to-memory `{ins.mnemonic} {ins.operands[0]}, {ins.operands[1]}`. Route via a register (e.g., AL/AX).",
                    })

            # DIV/IDIV stale DX/AH check (look back 4 instructions)
            if ins.mnemonic in ("DIV", "IDIV") and ins.operands:
                op0 = ins.operands[0].strip().upper()
                window = [prog.instructions[j].raw.upper() for j in range(max(0, ins.index - 5), ins.index)]
                win_text = "\n".join(window)
                if op0 in REG16_NAMES:
                    if not any(k in win_text for k in ("DX, 0", "DX,0", "XOR DX", "SUB DX", "CWD", "MOV DX")):
                        warnings.append({
                            "line": ins.line,
                            "code": "DIV16_STALE_DX",
                            "message": f"16-bit `{ins.mnemonic} {op0}` divides `DX:AX`. Make sure `DX` is cleared (`XOR DX, DX` for DIV or `CWD` for IDIV) to prevent Divide Overflow (INT 0).",
                        })
                elif op0 in REG8_NAMES:
                    if not any(k in win_text for k in ("AH, 0", "AH,0", "XOR AH", "SUB AH", "CBW", "MOV AH", "MOV AX")):
                        warnings.append({
                            "line": ins.line,
                            "code": "DIV8_STALE_AH",
                            "message": f"8-bit `{ins.mnemonic} {op0}` divides `AX` (AH:AL). Clear `AH` (`XOR AH, AH` or `CBW`) if a previous remainder could be left in AH.",
                        })

        # emu8086.inc dependency check: DEFINE_PRINT_NUM REQUIRES DEFINE_PRINT_NUM_UNS!
        if "PRINT_NUM" in prog.defined_helpers and "PRINT_NUM_UNS" not in prog.defined_helpers:
            errors.append({
                "line": 0,
                "code": "EMU_PRINT_NUM_REQUIRES_UNS",
                "message": "emu8086.inc bug/requirement: `DEFINE_PRINT_NUM` calls `PRINT_NUM_UNS` internally! You MUST also add `DEFINE_PRINT_NUM_UNS` before `END`.",
            })

        if (uses_inc_macro or prog.defined_helpers or called_helpers) and not has_inc_emu8086:
            errors.append({
                "line": 1,
                "code": "MISSING_EMU8086_INC",
                "message": "Program uses emu8086.inc macros/procedures without `include 'emu8086.inc'` at the top.",
            })

        # EXE segment initialization checks
        if prog.mode == "EXE":
            if prog.variables and not has_ds_init:
                warnings.append({
                    "line": 0,
                    "code": "EXE_DS_UNINIT",
                    "message": "EXE program defines variables in data segment, but DS is never initialized (`MOV AX, data` / `MOV DS, AX`).",
                })
            if (has_extra_seg or has_string_es_op) and not has_es_init:
                warnings.append({
                    "line": 0,
                    "code": "EXE_ES_UNINIT",
                    "message": "EXE program uses extra segment or string ops (`MOVSB/STOSB/SCASB/CMPSB`) without initializing `ES` (`MOV AX, extra` / `MOV ES, AX`).",
                })

        # Check INT 21h AH=09h strings for trailing '$'
        for ins in prog.instructions:
            if ins.mnemonic == "INT" and ins.operands and ins.operands[0].upper() in ("21H", "0X21", "33"):
                # Inspect preceding 4 instructions for AH=09h and DX variable
                win = prog.instructions[max(0, ins.index - 4) : ins.index]
                is_09 = any(
                    (w.mnemonic == "MOV" and len(w.operands) == 2 and w.operands[0].upper() == "AH" and w.operands[1].upper() in ("9", "09H", "9H"))
                    for w in win
                )
                if is_09:
                    for w in win:
                        if w.mnemonic in ("LEA", "MOV") and len(w.operands) == 2 and w.operands[0].upper() == "DX":
                            vref = re.sub(r"^OFFSET\s+", "", w.operands[1], flags=re.IGNORECASE).strip().upper()
                            if vref in prog.variables:
                                v = prog.variables[vref]
                                phys = (v.segment << 4) + v.offset
                                blob = prog.memory_image.get(phys, b"")
                                if ord("$") not in blob:
                                    warnings.append({
                                        "line": ins.line,
                                        "code": "INT21_09_NO_DOLLAR",
                                        "message": f"Variable `{v.name}` printed via `INT 21h / AH=09h` does not contain a `'$'` terminator!",
                                    })

    # Unclosed blocks
    for pname, pline in proc_stack:
        errors.append({"line": pline, "code": "UNCLOSED_PROC", "message": f"Procedure `{pname}` is missing `{pname} ENDP`."})
    for mname, mline in macro_stack:
        errors.append({"line": mline, "code": "UNCLOSED_MACRO", "message": f"Macro `{mname}` is missing `ENDM`."})
    if seg_depth != 0:
        warnings.append({"line": 0, "code": "UNBALANCED_SEGMENT", "message": f"Unbalanced SEGMENT/ENDS count (delta={seg_depth})."})
    if not has_termination:
        warnings.append({"line": 0, "code": "NO_EXIT", "message": "No explicit termination (`RET`, `INT 20h`, or `MOV AX, 4C00h / INT 21h`) found."})

    return {
        "valid": len(errors) == 0,
        "error_count": len(errors),
        "warning_count": len(warnings),
        "errors": errors,
        "warnings": warnings,
        "exam_tips": tips,
    }
