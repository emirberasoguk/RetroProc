"""8086 Instruction Executor, DOS/BIOS Interrupts, emu8086.inc Runtime, and Step Tracer."""

from __future__ import annotations
from dataclasses import dataclass
import datetime
import re
from typing import Any, Dict, List, Optional, Tuple

from cpu import (
    CPU8086,
    FLAG_AF,
    FLAG_CF,
    FLAG_DF,
    FLAG_IF,
    FLAG_OF,
    FLAG_PF,
    FLAG_SF,
    FLAG_ZF,
    REG8_NAMES,
    REG16_NAMES,
    SEG_NAMES,
    to_signed8,
    to_signed16,
)
from parser import AssembledProgram, AssemblyError, Instruction, eval_const_expr, parse_number


class ExecutionError(Exception):
    def __init__(self, message: str, line: int = 0, raw: str = "") -> None:
        self.line = line
        self.raw = raw
        prefix = f"Runtime error at line {line} ({raw}): " if line else "Runtime error: "
        super().__init__(f"{prefix}{message}")


@dataclass
class OperandRef:
    kind: str  # "reg8", "reg16", "seg", "mem", "imm", "label"
    size: Optional[int]  # 8, 16, or None (unknown)
    reg: Optional[str] = None
    seg: Optional[int] = None
    off: Optional[int] = None
    imm: Optional[int] = None
    label_idx: Optional[int] = None


class Emulator8086:
    """Executes an AssembledProgram on a CPU8086 with optional step tracing."""

    def __init__(
        self,
        program: AssembledProgram,
        stdin_text: str = "",
        initial_ports: Optional[Dict[int, int]] = None,
        max_steps: int = 100000,
        trace: bool = False,
        trace_limit: int = 200,
    ) -> None:
        self.prog = program
        self.cpu = CPU8086(initial_ports=initial_ports)
        self.max_steps = max_steps
        self.trace_enabled = trace
        self.trace_limit = trace_limit
        self.trace_log: List[Dict[str, Any]] = []
        self.warnings: List[str] = list(program.warnings)

        # Initialize segments
        self.cpu.regs["CS"] = program.code_seg
        self.cpu.regs["SS"] = program.stack_seg
        if program.mode == "COM":
            self.cpu.regs["DS"] = program.code_seg
            self.cpu.regs["ES"] = program.code_seg
            self.cpu.regs["SP"] = 0xFFFE
            # Push 0x0000 return sentinel on stack (like DOS COM loader so top-level RET exits cleanly!)
            self.cpu.push16(0xFFFF)
        else:
            # EXE starts with DS/ES pointing to PSP (0700h), user must load @DATA!
            self.cpu.regs["DS"] = 0x0700
            self.cpu.regs["ES"] = 0x0700
            self.cpu.regs["SP"] = 0x0100
            self.cpu.push16(0xFFFF)

        # Load data memory image
        for phys, blob in program.memory_image.items():
            end = min(len(self.cpu.memory), phys + len(blob))
            self.cpu.memory[phys:end] = blob[: end - phys]

        # Prepare stdin queue (convert \n to CR 13 for DOS/BIOS keyboard input)
        for ch in stdin_text:
            code = ord(ch)
            if code == 10:
                self.cpu.stdin_queue.append(13)
            else:
                self.cpu.stdin_queue.append(code & 0xFF)

        self.pc: int = program.entry_index
        self.call_stack_sentinel = 0xFFFF

    # ---- Operand Resolution ----
    def _parse_operand(self, text: str, line: int, raw: str, allow_label: bool = False) -> OperandRef:
        t = text.strip()
        tu = t.upper()

        # Registers
        if tu in REG8_NAMES:
            return OperandRef("reg8", 8, reg=tu)
        if tu in REG16_NAMES:
            return OperandRef("reg16", 16, reg=tu)
        if tu in SEG_NAMES:
            return OperandRef("seg", 16, reg=tu)

        # SHORT / NEAR / FAR modifiers on jumps
        m_mod = re.match(r"^(?:SHORT|NEAR\s+PTR|NEAR|FAR\s+PTR|FAR)\s+(.+)$", t, flags=re.IGNORECASE)
        if m_mod:
            t = m_mod.group(1).strip()
            tu = t.upper()

        # OFFSET / SEG / TYPE / LENGTH / SIZE
        m_un = re.match(r"^(OFFSET|SEG|TYPE|LENGTH|SIZE)\s+([A-Za-z_@.$?][A-Za-z0-9_@.$?]*)(?:\s*([+-]\s*.+))?$", t, flags=re.IGNORECASE)
        if m_un:
            op = m_un.group(1).upper()
            sym = m_un.group(2).upper()
            extra = m_un.group(3)
            if sym in self.prog.variables:
                v = self.prog.variables[sym]
                base = {
                    "OFFSET": v.offset,
                    "SEG": v.segment,
                    "TYPE": v.elem_size,
                    "LENGTH": v.count,
                    "SIZE": v.byte_length,
                }[op]
            elif sym in self.prog.labels and op == "OFFSET":
                base = self.prog.labels[sym]
            elif sym in self.prog.constants and op == "SEG":
                base = self.prog.constants[sym]
            else:
                raise ExecutionError(f"Unknown symbol in {op} {sym}", line, raw)
            if extra:
                delta = eval_const_expr(extra, self.prog.constants, self.prog.variables)
                if delta is None:
                    raise ExecutionError(f"Cannot evaluate offset expression: {t}", line, raw)
                base += delta
            return OperandRef("imm", 16, imm=base & 0xFFFF)

        # Label reference (for jumps/calls)
        if allow_label and tu in self.prog.labels:
            return OperandRef("label", 16, label_idx=self.prog.labels[tu])

        # Pure numeric literal or EQU constant
        num = parse_number(t)
        if num is not None:
            return OperandRef("imm", None, imm=num)
        if tu in self.prog.constants:
            return OperandRef("imm", 16, imm=self.prog.constants[tu])

        # Size override: BYTE PTR / WORD PTR / B. / W.
        explicit_size: Optional[int] = None
        m_ptr = re.match(r"^(BYTE|WORD|DWORD)\s+PTR\s+(.+)$", t, flags=re.IGNORECASE)
        if m_ptr:
            explicit_size = {"BYTE": 8, "WORD": 16, "DWORD": 16}[m_ptr.group(1).upper()]
            t = m_ptr.group(2).strip()
            tu = t.upper()
        elif re.match(r"^B\.\s*(.+)$", t, flags=re.IGNORECASE):
            explicit_size = 8
            t = re.match(r"^B\.\s*(.+)$", t, flags=re.IGNORECASE).group(1).strip()
            tu = t.upper()
        elif re.match(r"^W\.\s*(.+)$", t, flags=re.IGNORECASE):
            explicit_size = 16
            t = re.match(r"^W\.\s*(.+)$", t, flags=re.IGNORECASE).group(1).strip()
            tu = t.upper()

        # Segment override: CS:[SI], ES:var, DS:[BX+2], SS:[BP+4]
        seg_override: Optional[str] = None
        m_seg = re.match(r"^(CS|DS|ES|SS)\s*:\s*(.+)$", t, flags=re.IGNORECASE)
        if m_seg:
            seg_override = m_seg.group(1).upper()
            t = m_seg.group(2).strip()
            tu = t.upper()

        # Constant expressions containing OFFSET/SEG/LENGTH/SIZE/TYPE anywhere (e.g. `sayac - offset metin`)
        if re.search(r"\b(OFFSET|SEG|TYPE|LENGTH|SIZE)\b", t, flags=re.IGNORECASE) and "[" not in t:
            cval = eval_const_expr(t, self.prog.constants, self.prog.variables)
            if cval is not None:
                return OperandRef("imm", 16, imm=cval & 0xFFFF)

        # Direct variable name (in MASM/emu8086, `MOV AX, var` reads memory at var!)
        if tu in self.prog.variables:
            v = self.prog.variables[tu]
            seg_val = self.cpu.regs[seg_override] if seg_override else self.cpu.regs["DS"]
            size = explicit_size or (8 if v.elem_size == 1 else 16)
            return OperandRef("mem", size, seg=seg_val, off=v.offset)

        # Difference of two variables without brackets (`sayac - metin`) -> immediate length
        if "[" not in t and "-" in t:
            id_toks = [x.upper() for x in re.findall(r"[A-Za-z_][A-Za-z0-9_]*", t)]
            if not any(r in ("BX", "BP", "SI", "DI") for r in id_toks):
                var_hits = [x for x in id_toks if x in self.prog.variables]
                if len(var_hits) >= 2:
                    cval = eval_const_expr(t, self.prog.constants, self.prog.variables)
                    if cval is not None:
                        return OperandRef("imm", 16, imm=cval & 0xFFFF)

        # Memory addressing with brackets: [BX+SI+4], arr[SI], var[BX+1], [1234h], var+2
        if "[" in t or any(vname in re.findall(r"[A-Za-z_][A-Za-z0-9_]*", tu) for vname in self.prog.variables):
            eff_off, uses_bp, inferred_size = self._eval_effective_address(t, line, raw)
            if seg_override:
                seg_val = self.cpu.regs[seg_override]
            else:
                seg_val = self.cpu.regs["SS"] if uses_bp else self.cpu.regs["DS"]
            size = explicit_size or inferred_size
            return OperandRef("mem", size, seg=seg_val, off=eff_off & 0xFFFF)

        # Constant arithmetic expression like `10 + 5` or `LEN - 1`
        cval = eval_const_expr(t, self.prog.constants, self.prog.variables)
        if cval is not None:
            return OperandRef("imm", None, imm=cval)

        if tu in self.prog.labels:
            return OperandRef("label", 16, label_idx=self.prog.labels[tu])

        raise ExecutionError(f"Unrecognized operand: '{text}'", line, raw)

    def _eval_effective_address(self, expr: str, line: int, raw: str) -> Tuple[int, bool, Optional[int]]:
        """Evaluate 8086 effective address like `arr[BX+SI+2]`, `[BP-4]`, `[0100h]`, `var+1`."""
        # Convert `arr[SI]` into `arr + SI`, `[BX][SI]` into `BX + SI`
        normalized = expr.replace("][", "+").replace("[", "+").replace("]", " ")
        # Clean leading '+'
        normalized = re.sub(r"^\s*\+", "", normalized)
        normalized = re.sub(r"\+\s*\+", "+", normalized)
        normalized = re.sub(r"\+\s*-", "-", normalized)

        toks = re.findall(r"'[^']*'|\"[^\"]*\"|[A-Za-z0-9_@.?]+|[+\-*/()]", normalized)
        if not toks:
            raise ExecutionError(f"Invalid memory expression: {expr}", line, raw)

        uses_bp = False
        inferred_size: Optional[int] = None
        parts: List[str] = []
        for tok in toks:
            if tok in "+-*/()":
                parts.append("//" if tok == "/" else tok)
                continue
            tu = tok.upper()
            if tu in ("BX", "BP", "SI", "DI"):
                if tu == "BP":
                    uses_bp = True
                parts.append(str(self.cpu.regs[tu]))
                continue
            if tu in REG16_NAMES:
                # Strict 8086 disallows AX/CX/DX/SP inside [], warn but allow? No, raise real 8086 error!
                raise ExecutionError(
                    f"Illegal 8086 base/index register '{tu}' in memory operand '{expr}' (only BX, BP, SI, DI allowed)",
                    line,
                    raw,
                )
            n = parse_number(tok)
            if n is not None:
                parts.append(str(n))
                continue
            if tu in self.prog.variables:
                v = self.prog.variables[tu]
                if inferred_size is None:
                    inferred_size = 8 if v.elem_size == 1 else 16
                parts.append(str(v.offset))
                continue
            if tu in self.prog.constants:
                parts.append(str(self.prog.constants[tu]))
                continue
            raise ExecutionError(f"Unknown symbol '{tok}' in memory operand '{expr}'", line, raw)

        py_expr = " ".join(parts)
        try:
            val = int(eval(py_expr, {"__builtins__": {}}, {}))
        except Exception as exc:
            raise ExecutionError(f"Failed evaluating effective address '{expr}': {exc}", line, raw)
        return val & 0xFFFF, uses_bp, inferred_size

    def _read_op(self, op: OperandRef, bits: int, line: int, raw: str) -> int:
        mask = 0xFF if bits == 8 else 0xFFFF
        if op.kind in ("reg8", "reg16", "seg"):
            return self.cpu.get_reg(op.reg) & mask
        if op.kind == "imm":
            return (op.imm or 0) & mask
        if op.kind == "mem":
            if bits == 8:
                return self.cpu.read_u8(op.seg, op.off)
            return self.cpu.read_u16(op.seg, op.off)
        raise ExecutionError(f"Cannot read from operand kind {op.kind}", line, raw)

    def _write_op(self, op: OperandRef, val: int, bits: int, line: int, raw: str) -> None:
        mask = 0xFF if bits == 8 else 0xFFFF
        v = val & mask
        if op.kind in ("reg8", "reg16", "seg"):
            self.cpu.set_reg(op.reg, v)
            return
        if op.kind == "mem":
            if bits == 8:
                self.cpu.write_u8(op.seg, op.off, v)
            else:
                self.cpu.write_u16(op.seg, op.off, v)
            return
        raise ExecutionError(f"Cannot write to operand kind {op.kind}", line, raw)

    def _infer_bits(self, dst: OperandRef, src: Optional[OperandRef], line: int, raw: str) -> int:
        if dst.size is not None and src is not None and src.size is not None and dst.size != src.size:
            raise ExecutionError(f"Operand size mismatch ({dst.size}-bit vs {src.size}-bit)", line, raw)
        if dst.size is not None:
            return dst.size
        if src is not None and src.size is not None:
            return src.size
        raise ExecutionError("Ambiguous operand size: specify BYTE PTR or WORD PTR", line, raw)

    # ---- Execution Loop ----
    def run(self) -> Dict[str, Any]:
        error_msg: Optional[str] = None
        stop_reason = "completed"

        try:
            while not self.cpu.halted:
                if self.pc < 0 or self.pc >= len(self.prog.instructions):
                    stop_reason = "end_of_instructions"
                    break
                if self.cpu.step_count >= self.max_steps:
                    stop_reason = f"max_steps_reached ({self.max_steps})"
                    break

                instr = self.prog.instructions[self.pc]
                before_regs = dict(self.cpu.regs) if self.trace_enabled else None
                before_flags = self.cpu.flags_dict() if self.trace_enabled else None

                self.cpu.regs["IP"] = (self.prog.org + self.pc * 2) & 0xFFFF
                next_pc = self._exec_instruction(instr)
                self.cpu.step_count += 1

                if self.trace_enabled and len(self.trace_log) < self.trace_limit:
                    reg_changes = {
                        k: f"{before_regs[k]:04X}h -> {self.cpu.regs[k]:04X}h"
                        for k in self.cpu.regs
                        if k != "IP" and self.cpu.regs[k] != before_regs[k]
                    }
                    after_flags = self.cpu.flags_dict()
                    flag_changes = {
                        k: f"{before_flags[k]}->{after_flags[k]}"
                        for k in after_flags
                        if after_flags[k] != before_flags[k]
                    }
                    self.trace_log.append({
                        "step": self.cpu.step_count,
                        "line": instr.line,
                        "instruction": instr.raw,
                        "reg_changes": reg_changes,
                        "flag_changes": flag_changes,
                    })

                self.pc = next_pc
        except ExecutionError as exc:
            error_msg = str(exc)
            stop_reason = "runtime_error"

        return self._build_result(stop_reason, error_msg)

    def _build_result(self, stop_reason: str, error_msg: Optional[str]) -> Dict[str, Any]:
        # Dump declared variables with decoded values
        vars_dump: Dict[str, Any] = {}
        for vu, info in self.prog.variables.items():
            phys = CPU8086.phys_addr(info.segment, info.offset)
            raw_bytes = bytes(self.cpu.memory[phys : phys + info.byte_length])
            if info.elem_size == 1:
                vals = list(raw_bytes[:64])
                as_str = "".join(chr(b) if 32 <= b <= 126 else "." for b in raw_bytes[:64])
                vars_dump[info.name] = {
                    "type": "DB",
                    "addr": f"{info.segment:04X}:{info.offset:04X}",
                    "bytes": vals,
                    "ascii": as_str,
                }
            elif info.elem_size == 2:
                words = [
                    raw_bytes[i] | (raw_bytes[i + 1] << 8)
                    for i in range(0, min(len(raw_bytes), 64), 2)
                ]
                vars_dump[info.name] = {
                    "type": "DW",
                    "addr": f"{info.segment:04X}:{info.offset:04X}",
                    "words_unsigned": words,
                    "words_signed": [to_signed16(w) for w in words],
                }
            else:
                dwords = [
                    int.from_bytes(raw_bytes[i : i + 4], "little")
                    for i in range(0, min(len(raw_bytes), 64), 4)
                ]
                vars_dump[info.name] = {
                    "type": "DD",
                    "addr": f"{info.segment:04X}:{info.offset:04X}",
                    "dwords": dwords,
                }

        # Top of stack snapshot (up to 8 words)
        stack_words: List[str] = []
        sp = self.cpu.regs["SP"]
        for i in range(8):
            addr = (sp + i * 2) & 0xFFFF
            if addr >= 0xFFFE and self.prog.mode == "COM":
                break
            w = self.cpu.read_u16(self.cpu.regs["SS"], addr)
            stack_words.append(f"[SS:{addr:04X}]={w:04X}h")

        res: Dict[str, Any] = {
            "ok": error_msg is None,
            "mode": self.prog.mode,
            "stop_reason": stop_reason,
            "exit_code": self.cpu.exit_code,
            "steps": self.cpu.step_count,
            "stdout": self.cpu.screen.get_stdout(),
            "screen": self.cpu.screen.render_text_screen(),
            "registers": {
                "AX": f"{self.cpu.regs['AX']:04X}h ({self.cpu.regs['AX']})",
                "BX": f"{self.cpu.regs['BX']:04X}h ({self.cpu.regs['BX']})",
                "CX": f"{self.cpu.regs['CX']:04X}h ({self.cpu.regs['CX']})",
                "DX": f"{self.cpu.regs['DX']:04X}h ({self.cpu.regs['DX']})",
                "SI": f"{self.cpu.regs['SI']:04X}h",
                "DI": f"{self.cpu.regs['DI']:04X}h",
                "BP": f"{self.cpu.regs['BP']:04X}h",
                "SP": f"{self.cpu.regs['SP']:04X}h",
                "CS": f"{self.cpu.regs['CS']:04X}h",
                "DS": f"{self.cpu.regs['DS']:04X}h",
                "SS": f"{self.cpu.regs['SS']:04X}h",
                "ES": f"{self.cpu.regs['ES']:04X}h",
            },
            "registers_raw": dict(self.cpu.regs),
            "flags": self.cpu.flags_dict(),
            "variables": vars_dump,
            "stack_top": stack_words,
            "devices": self.cpu.devices.summary(),
            "warnings": self.warnings,
        }
        if self.cpu.screen.pixels:
            res["vga_pixels_drawn"] = len(self.cpu.screen.pixels)
        if error_msg:
            res["error"] = error_msg
        if self.trace_enabled:
            res["trace"] = self.trace_log
        return res

    # ---- Instruction Dispatch ----
    def _exec_instruction(self, instr: Instruction) -> int:
        mn = instr.mnemonic
        ops = instr.operands
        lno = instr.line
        raw = instr.raw
        nxt = self.pc + 1

        # Built-in emu8086.inc macros
        if mn.startswith("__MACRO_"):
            self._exec_builtin_macro(mn[8:], ops, lno, raw)
            return nxt

        # String instructions (with optional REP/REPE/REPNE)
        if mn in ("MOVSB", "MOVSW", "LODSB", "LODSW", "STOSB", "STOSW", "CMPSB", "CMPSW", "SCASB", "SCASW"):
            self._exec_string(instr.prefix, mn, lno, raw)
            return nxt

        # Zero-operand control/flag instructions
        if mn == "NOP":
            return nxt
        if mn == "HLT":
            self.cpu.halted = True
            return nxt
        if mn == "CLC":
            self.cpu.set_flag(FLAG_CF, False)
            return nxt
        if mn == "STC":
            self.cpu.set_flag(FLAG_CF, True)
            return nxt
        if mn == "CMC":
            self.cpu.set_flag(FLAG_CF, not self.cpu.get_flag(FLAG_CF))
            return nxt
        if mn == "CLD":
            self.cpu.set_flag(FLAG_DF, False)
            return nxt
        if mn == "STD":
            self.cpu.set_flag(FLAG_DF, True)
            return nxt
        if mn == "CLI":
            self.cpu.set_flag(FLAG_IF, False)
            return nxt
        if mn == "STI":
            self.cpu.set_flag(FLAG_IF, True)
            return nxt
        if mn == "CBW":
            al = self.cpu.get_reg("AL")
            self.cpu.set_reg("AH", 0xFF if (al & 0x80) else 0x00)
            return nxt
        if mn == "CWD":
            ax = self.cpu.regs["AX"]
            self.cpu.regs["DX"] = 0xFFFF if (ax & 0x8000) else 0x0000
            return nxt
        if mn == "LAHF":
            self.cpu.set_reg("AH", self.cpu.flags & 0xFF)
            return nxt
        if mn == "SAHF":
            self.cpu.flags = (self.cpu.flags & 0xFF00) | (self.cpu.get_reg("AH") & 0xD5) | 0x02
            return nxt
        if mn == "PUSHF":
            self.cpu.push16(self.cpu.flags)
            return nxt
        if mn == "POPF":
            self.cpu.flags = self.cpu.pop16() | 0x0002
            return nxt
        if mn == "PUSHA":
            temp_sp = self.cpu.regs["SP"]
            for r in ("AX", "CX", "DX", "BX"):
                self.cpu.push16(self.cpu.regs[r])
            self.cpu.push16(temp_sp)
            for r in ("BP", "SI", "DI"):
                self.cpu.push16(self.cpu.regs[r])
            return nxt
        if mn == "POPA":
            for r in ("DI", "SI", "BP"):
                self.cpu.regs[r] = self.cpu.pop16()
            _ = self.cpu.pop16()  # skip SP
            for r in ("BX", "DX", "CX", "AX"):
                self.cpu.regs[r] = self.cpu.pop16()
            return nxt
        if mn in ("XLAT", "XLATB"):
            off = (self.cpu.regs["BX"] + self.cpu.get_reg("AL")) & 0xFFFF
            self.cpu.set_reg("AL", self.cpu.read_u8(self.cpu.regs["DS"], off))
            return nxt

        # BCD Adjust instructions
        if mn == "AAA":
            al = self.cpu.get_reg("AL")
            if (al & 0x0F) > 9 or self.cpu.get_flag(FLAG_AF):
                self.cpu.set_reg("AL", (al + 6) & 0x0F)
                self.cpu.set_reg("AH", (self.cpu.get_reg("AH") + 1) & 0xFF)
                self.cpu.set_flag(FLAG_AF, True)
                self.cpu.set_flag(FLAG_CF, True)
            else:
                self.cpu.set_reg("AL", al & 0x0F)
                self.cpu.set_flag(FLAG_AF, False)
                self.cpu.set_flag(FLAG_CF, False)
            return nxt
        if mn == "AAS":
            al = self.cpu.get_reg("AL")
            if (al & 0x0F) > 9 or self.cpu.get_flag(FLAG_AF):
                self.cpu.set_reg("AL", (al - 6) & 0x0F)
                self.cpu.set_reg("AH", (self.cpu.get_reg("AH") - 1) & 0xFF)
                self.cpu.set_flag(FLAG_AF, True)
                self.cpu.set_flag(FLAG_CF, True)
            else:
                self.cpu.set_reg("AL", al & 0x0F)
                self.cpu.set_flag(FLAG_AF, False)
                self.cpu.set_flag(FLAG_CF, False)
            return nxt
        if mn == "DAA":
            old_al = self.cpu.get_reg("AL")
            old_cf = self.cpu.get_flag(FLAG_CF)
            al = old_al
            self.cpu.set_flag(FLAG_CF, False)
            if (al & 0x0F) > 9 or self.cpu.get_flag(FLAG_AF):
                al += 6
                self.cpu.set_flag(FLAG_CF, old_cf or al > 0xFF)
                al &= 0xFF
                self.cpu.set_flag(FLAG_AF, True)
            else:
                self.cpu.set_flag(FLAG_AF, False)
            if old_al > 0x99 or old_cf:
                al = (al + 0x60) & 0xFF
                self.cpu.set_flag(FLAG_CF, True)
            self.cpu.set_reg("AL", al)
            self.cpu.update_szp(al, 8)
            return nxt
        if mn == "DAS":
            old_al = self.cpu.get_reg("AL")
            old_cf = self.cpu.get_flag(FLAG_CF)
            al = old_al
            self.cpu.set_flag(FLAG_CF, False)
            if (al & 0x0F) > 9 or self.cpu.get_flag(FLAG_AF):
                al -= 6
                self.cpu.set_flag(FLAG_CF, old_cf or al < 0)
                al &= 0xFF
                self.cpu.set_flag(FLAG_AF, True)
            else:
                self.cpu.set_flag(FLAG_AF, False)
            if old_al > 0x99 or old_cf:
                al = (al - 0x60) & 0xFF
                self.cpu.set_flag(FLAG_CF, True)
            self.cpu.set_reg("AL", al)
            self.cpu.update_szp(al, 8)
            return nxt
        if mn == "AAM":
            base = parse_number(ops[0]) if ops else 10
            if not base:
                raise ExecutionError("AAM divide by zero", lno, raw)
            al = self.cpu.get_reg("AL")
            self.cpu.set_reg("AH", al // base)
            self.cpu.set_reg("AL", al % base)
            self.cpu.update_szp(self.cpu.get_reg("AL"), 8)
            return nxt
        if mn == "AAD":
            base = parse_number(ops[0]) if ops else 10
            val = (self.cpu.get_reg("AH") * base + self.cpu.get_reg("AL")) & 0xFF
            self.cpu.set_reg("AL", val)
            self.cpu.set_reg("AH", 0)
            self.cpu.update_szp(val, 8)
            return nxt

        # Stack PUSH / POP
        if mn == "PUSH":
            op = self._parse_operand(ops[0], lno, raw)
            if op.size == 8:
                raise ExecutionError("8086 PUSH requires a 16-bit operand (cannot PUSH 8-bit register)", lno, raw)
            val = self._read_op(op, 16, lno, raw)
            self.cpu.push16(val)
            return nxt
        if mn == "POP":
            op = self._parse_operand(ops[0], lno, raw)
            if op.size == 8:
                raise ExecutionError("8086 POP requires a 16-bit operand (cannot POP 8-bit register)", lno, raw)
            if op.kind == "seg" and op.reg == "CS":
                raise ExecutionError("Cannot POP CS", lno, raw)
            val = self.cpu.pop16()
            self._write_op(op, val, 16, lno, raw)
            return nxt

        # MOV
        if mn == "MOV":
            dst = self._parse_operand(ops[0], lno, raw)
            src = self._parse_operand(ops[1], lno, raw)
            if dst.kind == "mem" and src.kind == "mem":
                raise ExecutionError("Illegal memory-to-memory MOV in 8086", lno, raw)
            if dst.kind == "seg" and src.kind == "imm":
                raise ExecutionError(
                    f"Illegal immediate-to-segment MOV ({ops[0]}, {ops[1]}): load into AX first, then MOV {ops[0]}, AX",
                    lno,
                    raw,
                )
            if dst.kind == "seg" and dst.reg == "CS":
                raise ExecutionError("Cannot MOV directly into CS", lno, raw)
            bits = self._infer_bits(dst, src, lno, raw)
            val = self._read_op(src, bits, lno, raw)
            self._write_op(dst, val, bits, lno, raw)
            return nxt

        # XCHG
        if mn == "XCHG":
            a = self._parse_operand(ops[0], lno, raw)
            b = self._parse_operand(ops[1], lno, raw)
            if a.kind == "mem" and b.kind == "mem":
                raise ExecutionError("Illegal memory-to-memory XCHG in 8086", lno, raw)
            bits = self._infer_bits(a, b, lno, raw)
            va = self._read_op(a, bits, lno, raw)
            vb = self._read_op(b, bits, lno, raw)
            self._write_op(a, vb, bits, lno, raw)
            self._write_op(b, va, bits, lno, raw)
            return nxt

        # LEA
        if mn == "LEA":
            dst = self._parse_operand(ops[0], lno, raw)
            src = self._parse_operand(ops[1], lno, raw)
            if dst.kind != "reg16":
                raise ExecutionError("LEA destination must be a 16-bit register", lno, raw)
            if src.kind != "mem":
                raise ExecutionError("LEA source must be a memory expression or variable", lno, raw)
            self.cpu.set_reg(dst.reg, src.off)
            return nxt

        # LDS / LES
        if mn in ("LDS", "LES"):
            dst = self._parse_operand(ops[0], lno, raw)
            src = self._parse_operand(ops[1], lno, raw)
            if dst.kind != "reg16" or src.kind != "mem":
                raise ExecutionError(f"{mn} requires reg16, mem32", lno, raw)
            off_val = self.cpu.read_u16(src.seg, src.off)
            seg_val = self.cpu.read_u16(src.seg, (src.off + 2) & 0xFFFF)
            self.cpu.set_reg(dst.reg, off_val)
            self.cpu.regs["DS" if mn == "LDS" else "ES"] = seg_val
            return nxt

        # Arithmetic: ADD, ADC, SUB, SBB, CMP
        if mn in ("ADD", "ADC", "SUB", "SBB", "CMP"):
            dst = self._parse_operand(ops[0], lno, raw)
            src = self._parse_operand(ops[1], lno, raw)
            if dst.kind == "mem" and src.kind == "mem":
                raise ExecutionError(f"Illegal memory-to-memory {mn} in 8086", lno, raw)
            bits = self._infer_bits(dst, src, lno, raw)
            a = self._read_op(dst, bits, lno, raw)
            b = self._read_op(src, bits, lno, raw)
            cf = 1 if self.cpu.get_flag(FLAG_CF) else 0
            if mn == "ADD":
                res = self.cpu.update_add_flags(a, b, 0, bits)
                self._write_op(dst, res, bits, lno, raw)
            elif mn == "ADC":
                res = self.cpu.update_add_flags(a, b, cf, bits)
                self._write_op(dst, res, bits, lno, raw)
            elif mn == "SUB":
                res = self.cpu.update_sub_flags(a, b, 0, bits)
                self._write_op(dst, res, bits, lno, raw)
            elif mn == "SBB":
                res = self.cpu.update_sub_flags(a, b, cf, bits)
                self._write_op(dst, res, bits, lno, raw)
            elif mn == "CMP":
                self.cpu.update_sub_flags(a, b, 0, bits)
            return nxt

        # INC / DEC / NEG / NOT
        if mn in ("INC", "DEC", "NEG", "NOT"):
            dst = self._parse_operand(ops[0], lno, raw)
            bits = self._infer_bits(dst, None, lno, raw)
            a = self._read_op(dst, bits, lno, raw)
            if mn == "INC":
                # 8086 INC does NOT modify CF!
                res = self.cpu.update_add_flags(a, 1, 0, bits, update_cf=False)
            elif mn == "DEC":
                # 8086 DEC does NOT modify CF!
                res = self.cpu.update_sub_flags(a, 1, 0, bits, update_cf=False)
            elif mn == "NEG":
                res = self.cpu.update_sub_flags(0, a, 0, bits, update_cf=True)
                self.cpu.set_flag(FLAG_CF, a != 0)
            else:  # NOT (no flags affected)
                res = (~a) & (0xFF if bits == 8 else 0xFFFF)
            self._write_op(dst, res, bits, lno, raw)
            return nxt

        # Logic: AND, OR, XOR, TEST
        if mn in ("AND", "OR", "XOR", "TEST"):
            dst = self._parse_operand(ops[0], lno, raw)
            src = self._parse_operand(ops[1], lno, raw)
            if dst.kind == "mem" and src.kind == "mem":
                raise ExecutionError(f"Illegal memory-to-memory {mn} in 8086", lno, raw)
            bits = self._infer_bits(dst, src, lno, raw)
            a = self._read_op(dst, bits, lno, raw)
            b = self._read_op(src, bits, lno, raw)
            if mn == "AND":
                res = self.cpu.update_logic_flags(a & b, bits)
                self._write_op(dst, res, bits, lno, raw)
            elif mn == "OR":
                res = self.cpu.update_logic_flags(a | b, bits)
                self._write_op(dst, res, bits, lno, raw)
            elif mn == "XOR":
                res = self.cpu.update_logic_flags(a ^ b, bits)
                self._write_op(dst, res, bits, lno, raw)
            elif mn == "TEST":
                self.cpu.update_logic_flags(a & b, bits)
            return nxt

        # MUL / IMUL
        if mn in ("MUL", "IMUL"):
            src = self._parse_operand(ops[0], lno, raw)
            if src.kind == "imm":
                raise ExecutionError(f"8086 {mn} does not accept an immediate operand (put it in a register first)", lno, raw)
            bits = self._infer_bits(src, None, lno, raw)
            v = self._read_op(src, bits, lno, raw)
            if bits == 8:
                if mn == "MUL":
                    prod = self.cpu.get_reg("AL") * v
                    self.cpu.regs["AX"] = prod & 0xFFFF
                    hi_nz = ((prod >> 8) & 0xFF) != 0
                else:
                    prod = to_signed8(self.cpu.get_reg("AL")) * to_signed8(v)
                    self.cpu.regs["AX"] = prod & 0xFFFF
                    hi_nz = prod < -128 or prod > 127
                self.cpu.set_flag(FLAG_CF, hi_nz)
                self.cpu.set_flag(FLAG_OF, hi_nz)
            else:
                if mn == "MUL":
                    prod = self.cpu.regs["AX"] * v
                    self.cpu.regs["AX"] = prod & 0xFFFF
                    self.cpu.regs["DX"] = (prod >> 16) & 0xFFFF
                    hi_nz = self.cpu.regs["DX"] != 0
                else:
                    prod = to_signed16(self.cpu.regs["AX"]) * to_signed16(v)
                    self.cpu.regs["AX"] = prod & 0xFFFF
                    self.cpu.regs["DX"] = (prod >> 16) & 0xFFFF
                    hi_nz = prod < -32768 or prod > 32767
                self.cpu.set_flag(FLAG_CF, hi_nz)
                self.cpu.set_flag(FLAG_OF, hi_nz)
            return nxt

        # DIV / IDIV
        if mn in ("DIV", "IDIV"):
            src = self._parse_operand(ops[0], lno, raw)
            if src.kind == "imm":
                raise ExecutionError(f"8086 {mn} does not accept an immediate operand (put divisor in a register first)", lno, raw)
            bits = self._infer_bits(src, None, lno, raw)
            d = self._read_op(src, bits, lno, raw)
            if bits == 8:
                if d == 0:
                    raise ExecutionError("Division by zero (INT 0)", lno, raw)
                if mn == "DIV":
                    num = self.cpu.regs["AX"]
                    q = num // d
                    r = num % d
                    if q > 0xFF:
                        raise ExecutionError(f"DIV overflow: {num} / {d} = {q} does not fit in AL (0..255)", lno, raw)
                    self.cpu.set_reg("AL", q)
                    self.cpu.set_reg("AH", r)
                else:
                    num = to_signed16(self.cpu.regs["AX"])
                    ds = to_signed8(d)
                    q = int(num / ds)  # truncate toward zero (8086 semantics)
                    r = num - q * ds
                    if q < -128 or q > 127:
                        raise ExecutionError(f"IDIV overflow: {num} / {ds} = {q} does not fit in signed AL (-128..127)", lno, raw)
                    self.cpu.set_reg("AL", q & 0xFF)
                    self.cpu.set_reg("AH", r & 0xFF)
            else:
                if d == 0:
                    raise ExecutionError("Division by zero (INT 0)", lno, raw)
                if mn == "DIV":
                    num = (self.cpu.regs["DX"] << 16) | self.cpu.regs["AX"]
                    q = num // d
                    r = num % d
                    if q > 0xFFFF:
                        raise ExecutionError(
                            f"16-bit DIV overflow: DX:AX ({num}) / {d} = {q} exceeds 65535 (did you forget XOR DX, DX?)",
                            lno,
                            raw,
                        )
                    self.cpu.regs["AX"] = q & 0xFFFF
                    self.cpu.regs["DX"] = r & 0xFFFF
                else:
                    u32 = (self.cpu.regs["DX"] << 16) | self.cpu.regs["AX"]
                    num = u32 - 0x100000000 if (u32 & 0x80000000) else u32
                    ds = to_signed16(d)
                    q = int(num / ds)
                    r = num - q * ds
                    if q < -32768 or q > 32767:
                        raise ExecutionError(f"16-bit IDIV overflow: {num} / {ds} = {q} (did you forget CWD?)", lno, raw)
                    self.cpu.regs["AX"] = q & 0xFFFF
                    self.cpu.regs["DX"] = r & 0xFFFF
            return nxt

        # Shifts & Rotates: SHL/SAL, SHR, SAR, ROL, ROR, RCL, RCR
        if mn in ("SHL", "SAL", "SHR", "SAR", "ROL", "ROR", "RCL", "RCR"):
            dst = self._parse_operand(ops[0], lno, raw)
            cnt_op = self._parse_operand(ops[1], lno, raw)
            bits = self._infer_bits(dst, None, lno, raw)
            if cnt_op.kind == "reg8" and cnt_op.reg == "CL":
                count = self.cpu.get_reg("CL")
            elif cnt_op.kind == "imm":
                count = cnt_op.imm
            else:
                raise ExecutionError(f"{mn} count must be 1, CL, or immediate", lno, raw)
            val = self._read_op(dst, bits, lno, raw)
            res = self._exec_shift_rotate(mn, val, count, bits)
            self._write_op(dst, res, bits, lno, raw)
            return nxt

        # IN / OUT virtual I/O ports
        if mn == "IN":
            dst = self._parse_operand(ops[0], lno, raw)
            src = self._parse_operand(ops[1], lno, raw)
            if dst.reg not in ("AL", "AX"):
                raise ExecutionError("IN destination must be AL or AX", lno, raw)
            port = self.cpu.regs["DX"] if (src.kind == "reg16" and src.reg == "DX") else self._read_op(src, 16, lno, raw)
            size = 8 if dst.reg == "AL" else 16
            val = self.cpu.devices.read_port(port, size)
            self.cpu.set_reg(dst.reg, val)
            return nxt

        if mn == "OUT":
            dst = self._parse_operand(ops[0], lno, raw)
            src = self._parse_operand(ops[1], lno, raw)
            if src.reg not in ("AL", "AX"):
                raise ExecutionError("OUT source must be AL or AX", lno, raw)
            port = self.cpu.regs["DX"] if (dst.kind == "reg16" and dst.reg == "DX") else self._read_op(dst, 16, lno, raw)
            size = 8 if src.reg == "AL" else 16
            val = self.cpu.get_reg(src.reg)
            self.cpu.devices.write_port(port, val, size, step=self.cpu.step_count)
            return nxt

        # Unconditional & Conditional Jumps
        if mn == "JMP":
            target = self._parse_operand(ops[0], lno, raw, allow_label=True)
            if target.kind == "label":
                return target.label_idx
            raise ExecutionError(f"Unsupported JMP target: {ops[0]}", lno, raw)

        if mn in (
            "JE", "JZ", "JNE", "JNZ",
            "JA", "JNBE", "JAE", "JNB", "JNC", "JB", "JNAE", "JC", "JBE", "JNA",
            "JG", "JNLE", "JGE", "JNL", "JL", "JNGE", "JLE", "JNG",
            "JO", "JNO", "JS", "JNS", "JP", "JPE", "JNP", "JPO", "JCXZ",
        ):
            if self._eval_jcc(mn):
                target = self._parse_operand(ops[0], lno, raw, allow_label=True)
                if target.kind != "label":
                    raise ExecutionError(f"Unknown jump label: {ops[0]}", lno, raw)
                return target.label_idx
            return nxt

        # LOOP family
        if mn in ("LOOP", "LOOPE", "LOOPZ", "LOOPNE", "LOOPNZ"):
            cx = (self.cpu.regs["CX"] - 1) & 0xFFFF
            self.cpu.regs["CX"] = cx
            take = cx != 0
            if mn in ("LOOPE", "LOOPZ"):
                take = take and self.cpu.get_flag(FLAG_ZF)
            elif mn in ("LOOPNE", "LOOPNZ"):
                take = take and not self.cpu.get_flag(FLAG_ZF)
            if take:
                target = self._parse_operand(ops[0], lno, raw, allow_label=True)
                if target.kind != "label":
                    raise ExecutionError(f"Unknown loop label: {ops[0]}", lno, raw)
                return target.label_idx
            return nxt

        # CALL / RET
        if mn == "CALL":
            tname = ops[0].strip().upper()
            # Built-in emu8086.inc helper routines
            if tname in ("SCAN_NUM", "PRINT_NUM", "PRINT_NUM_UNS", "PRINT_STRING", "PTHIS", "GET_STRING", "CLEAR_SCREEN"):
                if tname not in self.prog.defined_helpers and tname not in self.prog.labels:
                    raise ExecutionError(
                        f"Procedure '{tname}' called without declaring DEFINE_{tname} (emu8086.inc requires DEFINE_{tname} before END)",
                        lno,
                        raw,
                    )
                if tname not in self.prog.labels:
                    self._exec_emu8086_helper(tname, instr)
                    return nxt
            target = self._parse_operand(ops[0], lno, raw, allow_label=True)
            if target.kind != "label":
                raise ExecutionError(f"Unknown CALL target: {ops[0]}", lno, raw)
            self.cpu.push16(nxt)
            return target.label_idx

        if mn in ("RET", "RETN", "RETF", "IRET"):
            ret_addr = self.cpu.pop16()
            if ops:
                pop_bytes = parse_number(ops[0]) or 0
                self.cpu.regs["SP"] = (self.cpu.regs["SP"] + pop_bytes) & 0xFFFF
            if ret_addr == self.call_stack_sentinel:
                self.cpu.halted = True
                self.cpu.exit_code = 0
                return nxt
            return ret_addr

        # INT
        if mn == "INT":
            vec = parse_number(ops[0])
            if vec is None:
                raise ExecutionError(f"Invalid interrupt vector: {ops[0]}", lno, raw)
            self._exec_int(vec & 0xFF, lno, raw)
            return nxt

        raise ExecutionError(f"Unsupported instruction: {mn}", lno, raw)

    # ---- Condition Evaluation ----
    def _eval_jcc(self, mn: str) -> bool:
        cf = self.cpu.get_flag(FLAG_CF)
        zf = self.cpu.get_flag(FLAG_ZF)
        sf = self.cpu.get_flag(FLAG_SF)
        of = self.cpu.get_flag(FLAG_OF)
        pf = self.cpu.get_flag(FLAG_PF)
        table = {
            "JE": zf, "JZ": zf,
            "JNE": not zf, "JNZ": not zf,
            "JC": cf, "JB": cf, "JNAE": cf,
            "JNC": not cf, "JAE": not cf, "JNB": not cf,
            "JA": (not cf) and (not zf), "JNBE": (not cf) and (not zf),
            "JBE": cf or zf, "JNA": cf or zf,
            "JG": (not zf) and (sf == of), "JNLE": (not zf) and (sf == of),
            "JGE": sf == of, "JNL": sf == of,
            "JL": sf != of, "JNGE": sf != of,
            "JLE": zf or (sf != of), "JNG": zf or (sf != of),
            "JO": of, "JNO": not of,
            "JS": sf, "JNS": not sf,
            "JP": pf, "JPE": pf,
            "JNP": not pf, "JPO": not pf,
            "JCXZ": self.cpu.regs["CX"] == 0,
        }
        return table[mn]

    # ---- Shifts & Rotates ----
    def _exec_shift_rotate(self, mn: str, val: int, count: int, bits: int) -> int:
        mask = 0xFF if bits == 8 else 0xFFFF
        sign_bit = 0x80 if bits == 8 else 0x8000
        res = val & mask
        if count <= 0:
            return res
        last_cf = self.cpu.get_flag(FLAG_CF)
        for _ in range(count):
            if mn in ("SHL", "SAL"):
                last_cf = bool(res & sign_bit)
                res = (res << 1) & mask
            elif mn == "SHR":
                last_cf = bool(res & 1)
                res = (res >> 1) & mask
            elif mn == "SAR":
                last_cf = bool(res & 1)
                msb = res & sign_bit
                res = ((res >> 1) | msb) & mask
            elif mn == "ROL":
                msb = 1 if (res & sign_bit) else 0
                last_cf = bool(msb)
                res = ((res << 1) | msb) & mask
            elif mn == "ROR":
                lsb = res & 1
                last_cf = bool(lsb)
                res = ((res >> 1) | (lsb << (bits - 1))) & mask
            elif mn == "RCL":
                msb = bool(res & sign_bit)
                res = ((res << 1) | (1 if last_cf else 0)) & mask
                last_cf = msb
            elif mn == "RCR":
                lsb = bool(res & 1)
                res = ((res >> 1) | ((1 if last_cf else 0) << (bits - 1))) & mask
                last_cf = lsb
        self.cpu.set_flag(FLAG_CF, last_cf)
        if mn in ("SHL", "SAL", "SHR", "SAR"):
            self.cpu.update_szp(res, bits)
        if count == 1:
            if mn in ("SHL", "SAL", "ROL", "RCL"):
                self.cpu.set_flag(FLAG_OF, bool(res & sign_bit) != last_cf)
            elif mn == "SHR":
                self.cpu.set_flag(FLAG_OF, bool(val & sign_bit))
            elif mn == "SAR":
                self.cpu.set_flag(FLAG_OF, False)
            elif mn in ("ROR", "RCR"):
                b1 = bool(res & sign_bit)
                b2 = bool(res & (sign_bit >> 1))
                self.cpu.set_flag(FLAG_OF, b1 != b2)
        return res

    # ---- String Instructions ----
    def _exec_string(self, prefix: Optional[str], mn: str, lno: int, raw: str) -> None:
        is_word = mn.endswith("W")
        step = 2 if is_word else 1
        delta = -step if self.cpu.get_flag(FLAG_DF) else step

        def one_iter() -> None:
            si = self.cpu.regs["SI"]
            di = self.cpu.regs["DI"]
            ds = self.cpu.regs["DS"]
            es = self.cpu.regs["ES"]
            if mn == "MOVSB":
                self.cpu.write_u8(es, di, self.cpu.read_u8(ds, si))
                self.cpu.regs["SI"] = (si + delta) & 0xFFFF
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF
            elif mn == "MOVSW":
                self.cpu.write_u16(es, di, self.cpu.read_u16(ds, si))
                self.cpu.regs["SI"] = (si + delta) & 0xFFFF
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF
            elif mn == "LODSB":
                self.cpu.set_reg("AL", self.cpu.read_u8(ds, si))
                self.cpu.regs["SI"] = (si + delta) & 0xFFFF
            elif mn == "LODSW":
                self.cpu.regs["AX"] = self.cpu.read_u16(ds, si)
                self.cpu.regs["SI"] = (si + delta) & 0xFFFF
            elif mn == "STOSB":
                self.cpu.write_u8(es, di, self.cpu.get_reg("AL"))
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF
            elif mn == "STOSW":
                self.cpu.write_u16(es, di, self.cpu.regs["AX"])
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF
            elif mn == "CMPSB":
                a = self.cpu.read_u8(ds, si)
                b = self.cpu.read_u8(es, di)
                self.cpu.update_sub_flags(a, b, 0, 8)
                self.cpu.regs["SI"] = (si + delta) & 0xFFFF
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF
            elif mn == "CMPSW":
                a = self.cpu.read_u16(ds, si)
                b = self.cpu.read_u16(es, di)
                self.cpu.update_sub_flags(a, b, 0, 16)
                self.cpu.regs["SI"] = (si + delta) & 0xFFFF
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF
            elif mn == "SCASB":
                a = self.cpu.get_reg("AL")
                b = self.cpu.read_u8(es, di)
                self.cpu.update_sub_flags(a, b, 0, 8)
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF
            elif mn == "SCASW":
                a = self.cpu.regs["AX"]
                b = self.cpu.read_u16(es, di)
                self.cpu.update_sub_flags(a, b, 0, 16)
                self.cpu.regs["DI"] = (di + delta) & 0xFFFF

        if prefix is None:
            one_iter()
            return

        is_cmp = mn in ("CMPSB", "CMPSW", "SCASB", "SCASW")
        while self.cpu.regs["CX"] > 0:
            one_iter()
            self.cpu.regs["CX"] = (self.cpu.regs["CX"] - 1) & 0xFFFF
            if is_cmp:
                if prefix in ("REPE", "REPZ") and not self.cpu.get_flag(FLAG_ZF):
                    break
                if prefix in ("REPNE", "REPNZ") and self.cpu.get_flag(FLAG_ZF):
                    break

    # ---- DOS & BIOS Interrupts ----
    def _pop_key(self) -> int:
        if self.cpu.stdin_queue:
            return self.cpu.stdin_queue.pop(0)
        return 13  # Enter if stdin exhausted

    def _exec_int(self, vec: int, lno: int, raw: str) -> None:
        if vec == 0x20:
            self.cpu.halted = True
            self.cpu.exit_code = 0
            return

        if vec == 0x21:
            ah = self.cpu.get_reg("AH")
            if ah == 0x01:  # Read char with echo
                ch = self._pop_key()
                self.cpu.set_reg("AL", ch)
                self.cpu.screen.put_char(ch)
            elif ah == 0x02:  # Display char in DL
                dl = self.cpu.get_reg("DL")
                self.cpu.screen.put_char(dl)
                self.cpu.set_reg("AL", dl)
            elif ah == 0x06:  # Direct console I/O
                dl = self.cpu.get_reg("DL")
                if dl == 0xFF:
                    if self.cpu.stdin_queue:
                        self.cpu.set_reg("AL", self.cpu.stdin_queue.pop(0))
                        self.cpu.set_flag(FLAG_ZF, False)
                    else:
                        self.cpu.set_reg("AL", 0)
                        self.cpu.set_flag(FLAG_ZF, True)
                else:
                    self.cpu.screen.put_char(dl)
            elif ah in (0x07, 0x08):  # Read char without echo
                self.cpu.set_reg("AL", self._pop_key())
            elif ah == 0x09:  # Print '$'-terminated string at DS:DX
                ds = self.cpu.regs["DS"]
                off = self.cpu.regs["DX"]
                for _ in range(4096):
                    b = self.cpu.read_u8(ds, off)
                    if b == ord("$"):
                        break
                    self.cpu.screen.put_char(b)
                    off = (off + 1) & 0xFFFF
            elif ah == 0x0A:  # Buffered keyboard input at DS:DX
                ds = self.cpu.regs["DS"]
                dx = self.cpu.regs["DX"]
                max_len = self.cpu.read_u8(ds, dx)
                if max_len == 0:
                    max_len = 255
                chars: List[int] = []
                while len(chars) < max_len - 1:
                    if not self.cpu.stdin_queue:
                        break
                    c = self.cpu.stdin_queue.pop(0)
                    if c == 13:
                        break
                    chars.append(c)
                    self.cpu.screen.put_char(c)
                self.cpu.write_u8(ds, (dx + 1) & 0xFFFF, len(chars))
                for idx, b in enumerate(chars):
                    self.cpu.write_u8(ds, (dx + 2 + idx) & 0xFFFF, b)
                self.cpu.write_u8(ds, (dx + 2 + len(chars)) & 0xFFFF, 13)
            elif ah == 0x0B:  # Check stdin status
                self.cpu.set_reg("AL", 0xFF if self.cpu.stdin_queue else 0x00)
            elif ah == 0x2A:  # Get system date
                now = datetime.datetime.now()
                self.cpu.regs["CX"] = now.year
                self.cpu.set_reg("DH", now.month)
                self.cpu.set_reg("DL", now.day)
                self.cpu.set_reg("AL", (now.weekday() + 1) % 7)
            elif ah == 0x2C:  # Get system time
                now = datetime.datetime.now()
                self.cpu.set_reg("CH", now.hour)
                self.cpu.set_reg("CL", now.minute)
                self.cpu.set_reg("DH", now.second)
                self.cpu.set_reg("DL", now.microsecond // 10000)
            elif ah == 0x4C or ah == 0x00:  # Terminate
                self.cpu.halted = True
                self.cpu.exit_code = self.cpu.get_reg("AL")
            else:
                self.warnings.append(f"Line {lno}: Unhandled INT 21h AH={ah:02X}h (ignored)")
            return

        if vec == 0x10:
            ah = self.cpu.get_reg("AH")
            if ah == 0x00:  # Set video mode
                self.cpu.screen.mode = self.cpu.get_reg("AL")
                self.cpu.screen.clear()
            elif ah == 0x01:  # Cursor shape (no-op)
                pass
            elif ah == 0x02:  # Set cursor position DH=row, DL=col
                self.cpu.screen.cursor_row = min(self.cpu.screen.rows - 1, self.cpu.get_reg("DH"))
                self.cpu.screen.cursor_col = min(self.cpu.screen.cols - 1, self.cpu.get_reg("DL"))
            elif ah == 0x03:  # Get cursor position
                self.cpu.set_reg("DH", self.cpu.screen.cursor_row)
                self.cpu.set_reg("DL", self.cpu.screen.cursor_col)
                self.cpu.regs["CX"] = 0x0607
            elif ah == 0x06:  # Scroll up / clear screen
                al = self.cpu.get_reg("AL")
                bh = self.cpu.get_reg("BH")
                if al == 0:
                    self.cpu.screen.clear()
                else:
                    self.cpu.screen.scroll_up(al, bh)
            elif ah == 0x08:  # Read char/attr at cursor
                r, c = self.cpu.screen.cursor_row, self.cpu.screen.cursor_col
                self.cpu.set_reg("AL", ord(self.cpu.screen.grid[r][c]))
                self.cpu.set_reg("AH", self.cpu.screen.attrs[r][c])
            elif ah in (0x09, 0x0A):  # Write char/attr CX times at cursor (without moving cursor)
                al = self.cpu.get_reg("AL")
                bl = self.cpu.get_reg("BL") if ah == 0x09 else 0x07
                cnt = self.cpu.regs["CX"]
                r, c = self.cpu.screen.cursor_row, self.cpu.screen.cursor_col
                for i in range(cnt):
                    cc = (c + i) % self.cpu.screen.cols
                    rr = r + (c + i) // self.cpu.screen.cols
                    if rr < self.cpu.screen.rows:
                        self.cpu.screen.grid[rr][cc] = chr(al) if 32 <= al <= 126 else " "
                        self.cpu.screen.attrs[rr][cc] = bl
                        self.cpu.screen.stdout_stream.append(chr(al) if 32 <= al <= 126 else " ")
            elif ah == 0x0C:  # Write pixel CX=x, DX=y, AL=color
                self.cpu.screen.pixels[(self.cpu.regs["CX"], self.cpu.regs["DX"])] = self.cpu.get_reg("AL")
            elif ah == 0x0D:  # Read pixel
                self.cpu.set_reg("AL", self.cpu.screen.pixels.get((self.cpu.regs["CX"], self.cpu.regs["DX"]), 0))
            elif ah == 0x0E:  # Teletype output AL
                self.cpu.screen.put_char(self.cpu.get_reg("AL"))
            elif ah == 0x13:  # Write string ES:BP length CX at DH,DL
                es = self.cpu.regs["ES"]
                bp = self.cpu.regs["BP"]
                cnt = self.cpu.regs["CX"]
                self.cpu.screen.cursor_row = min(self.cpu.screen.rows - 1, self.cpu.get_reg("DH"))
                self.cpu.screen.cursor_col = min(self.cpu.screen.cols - 1, self.cpu.get_reg("DL"))
                for i in range(cnt):
                    b = self.cpu.read_u8(es, (bp + i) & 0xFFFF)
                    self.cpu.screen.put_char(b)
            return

        if vec == 0x16:
            ah = self.cpu.get_reg("AH")
            if ah == 0x00:  # Blocking key read -> AL=ASCII, AH=scancode
                ch = self._pop_key()
                self.cpu.set_reg("AL", ch)
                self.cpu.set_reg("AH", 0x1C if ch == 13 else 0x00)
            elif ah == 0x01:  # Peek key -> ZF=1 if empty
                if self.cpu.stdin_queue:
                    self.cpu.set_reg("AL", self.cpu.stdin_queue[0])
                    self.cpu.set_flag(FLAG_ZF, False)
                else:
                    self.cpu.set_flag(FLAG_ZF, True)
            return

        if vec == 0x15:
            # AH=86h Wait CX:DX microseconds — succeed immediately in simulation
            self.cpu.set_flag(FLAG_CF, False)
            return

        if vec == 0x1A:
            # System clock ticks
            self.cpu.regs["CX"] = 0
            self.cpu.regs["DX"] = (self.cpu.step_count * 18) & 0xFFFF
            return

        self.warnings.append(f"Line {lno}: Unhandled INT {vec:02X}h (ignored)")

    # ---- emu8086.inc Built-in Macros & Procedures ----
    def _exec_builtin_macro(self, name: str, args: List[str], lno: int, raw: str) -> None:
        if name == "PUTC":
            if not args:
                return
            op = self._parse_operand(args[0], lno, raw)
            ch = self._read_op(op, 8, lno, raw)
            self.cpu.screen.put_char(ch)
        elif name in ("PRINT", "PRINTN"):
            if args:
                s = args[0].strip()
                if len(s) >= 2 and s[0] in ("'", '"') and s[-1] == s[0]:
                    s = s[1:-1]
                for ch in s:
                    self.cpu.screen.put_char(ord(ch))
            if name == "PRINTN":
                self.cpu.screen.put_char(13)
                self.cpu.screen.put_char(10)
        elif name == "GOTOXY":
            if len(args) >= 2:
                col = self._read_op(self._parse_operand(args[0], lno, raw), 8, lno, raw)
                row = self._read_op(self._parse_operand(args[1], lno, raw), 8, lno, raw)
                self.cpu.screen.cursor_col = min(self.cpu.screen.cols - 1, col)
                self.cpu.screen.cursor_row = min(self.cpu.screen.rows - 1, row)
        elif name in ("CURSOROFF", "CURSORON"):
            pass

    def _exec_emu8086_helper(self, name: str, instr: Instruction) -> None:
        if name == "SCAN_NUM":
            # Read signed integer from stdin into CX (matches emu8086.inc SCAN_NUM!)
            digits: List[str] = []
            neg = False
            while self.cpu.stdin_queue:
                ch = self.cpu.stdin_queue.pop(0)
                if ch == 13:
                    break
                if ch == ord("-") and not digits:
                    neg = True
                    self.cpu.screen.put_char(ch)
                elif ord("0") <= ch <= ord("9"):
                    digits.append(chr(ch))
                    self.cpu.screen.put_char(ch)
            val = int("".join(digits)) if digits else 0
            if neg:
                val = -val
            self.cpu.regs["CX"] = val & 0xFFFF
        elif name == "PRINT_NUM":
            s = str(to_signed16(self.cpu.regs["AX"]))
            for ch in s:
                self.cpu.screen.put_char(ord(ch))
        elif name == "PRINT_NUM_UNS":
            s = str(self.cpu.regs["AX"] & 0xFFFF)
            for ch in s:
                self.cpu.screen.put_char(ord(ch))
        elif name == "PRINT_STRING":
            ds = self.cpu.regs["DS"]
            si = self.cpu.regs["SI"]
            for _ in range(4096):
                b = self.cpu.read_u8(ds, si)
                if b == 0:
                    break
                self.cpu.screen.put_char(b)
                si = (si + 1) & 0xFFFF
        elif name == "PTHIS":
            if instr.inline_data:
                for b in instr.inline_data:
                    if b == 0:
                        break
                    self.cpu.screen.put_char(b)
        elif name == "GET_STRING":
            ds = self.cpu.regs["DS"]
            di = self.cpu.regs["DI"]
            buf_size = self.cpu.regs["DX"]
            if buf_size <= 1:
                if buf_size == 1:
                    self.cpu.write_u8(ds, di, 0)
                return
            written = 0
            while written < buf_size - 1 and self.cpu.stdin_queue:
                c = self.cpu.stdin_queue.pop(0)
                if c == 13:
                    break
                self.cpu.write_u8(ds, (di + written) & 0xFFFF, c)
                self.cpu.screen.put_char(c)
                written += 1
            self.cpu.write_u8(ds, (di + written) & 0xFFFF, 0)
        elif name == "CLEAR_SCREEN":
            self.cpu.screen.clear()
