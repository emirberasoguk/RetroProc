"""emu8086 / 8086 Assembly Preprocessor, Data Layout Engine, and Instruction Parser."""

from __future__ import annotations
from dataclasses import dataclass, field
import re
from typing import Dict, List, Optional, Set, Tuple

from cpu import CPU8086, REG8_NAMES, REG16_NAMES, SEG_NAMES


ALL_REGS = set(REG8_NAMES) | set(REG16_NAMES) | set(SEG_NAMES)

REPEAT_PREFIXES = {"REP", "REPE", "REPZ", "REPNE", "REPNZ"}

BUILTIN_DEFINE_MACROS = {
    "DEFINE_SCAN_NUM": "SCAN_NUM",
    "DEFINE_PRINT_NUM": "PRINT_NUM",
    "DEFINE_PRINT_NUM_UNS": "PRINT_NUM_UNS",
    "DEFINE_PRINT_STRING": "PRINT_STRING",
    "DEFINE_PTHIS": "PTHIS",
    "DEFINE_GET_STRING": "GET_STRING",
    "DEFINE_CLEAR_SCREEN": "CLEAR_SCREEN",
}


class AssemblyError(Exception):
    def __init__(self, message: str, line: int = 0, source: str = "") -> None:
        self.line = line
        self.source = source
        prefix = f"Line {line}: " if line else ""
        super().__init__(f"{prefix}{message}")


@dataclass
class VariableInfo:
    name: str
    segment: int
    offset: int
    elem_size: int  # 1=DB, 2=DW, 4=DD
    byte_length: int
    count: int
    line: int


@dataclass
class Instruction:
    index: int
    line: int
    raw: str
    prefix: Optional[str]
    mnemonic: str
    operands: List[str]
    inline_data: Optional[bytes] = None  # For PTHIS inline db strings


@dataclass
class AssembledProgram:
    mode: str  # "COM" or "EXE"
    org: int
    code_seg: int
    data_seg: int
    stack_seg: int
    entry_index: int
    instructions: List[Instruction]
    labels: Dict[str, int]  # UPPER label -> instruction index
    variables: Dict[str, VariableInfo]  # UPPER var name -> VariableInfo
    constants: Dict[str, int]  # UPPER EQU name -> int value
    includes: List[str]
    defined_helpers: Set[str]  # e.g. {"SCAN_NUM", "PRINT_NUM", ...}
    start_devices: List[str]  # #start=LED_Display.exe#
    directives: List[str]
    memory_image: Dict[int, bytes]  # phys_addr -> bytes to load into CPU memory
    warnings: List[str] = field(default_factory=list)


def strip_comment(line: str) -> str:
    """Remove ';' comment outside single/double quoted strings."""
    in_s = False
    in_d = False
    for i, ch in enumerate(line):
        if ch == "'" and not in_d:
            in_s = not in_s
        elif ch == '"' and not in_s:
            in_d = not in_d
        elif ch == ";" and not in_s and not in_d:
            return line[:i]
    return line


def split_top_level(text: str, sep: str = ",") -> List[str]:
    """Split text on separator outside quotes and parentheses/brackets."""
    parts: List[str] = []
    buf: List[str] = []
    in_s = False
    in_d = False
    depth = 0
    for ch in text:
        if ch == "'" and not in_d:
            in_s = not in_s
            buf.append(ch)
        elif ch == '"' and not in_s:
            in_d = not in_d
            buf.append(ch)
        elif not in_s and not in_d:
            if ch in "([":
                depth += 1
                buf.append(ch)
            elif ch in ")]":
                depth = max(0, depth - 1)
                buf.append(ch)
            elif ch == sep and depth == 0:
                parts.append("".join(buf).strip())
                buf = []
            else:
                buf.append(ch)
        else:
            buf.append(ch)
    tail = "".join(buf).strip()
    if tail or parts:
        parts.append(tail)
    return [p for p in parts if p != ""]


def parse_number(token: str) -> Optional[int]:
    """Parse 8086 integer literal: 100h, 0FFh, 0x10, 1010b, 77o, 77q, -42, 'A'."""
    t = token.strip()
    if not t:
        return None
    if len(t) >= 2 and ((t[0] == "'" and t[-1] == "'") or (t[0] == '"' and t[-1] == '"')):
        inner = t[1:-1]
        if len(inner) == 1:
            return ord(inner)
        if len(inner) == 2:
            # 16-bit character constant in 8086 ('AB' -> 0x4142 or 0x4241; MASM uses high-byte first)
            return (ord(inner[0]) << 8) | ord(inner[1])
        return None

    sign = 1
    if t[0] == "-":
        sign = -1
        t = t[1:].strip()
    elif t[0] == "+":
        t = t[1:].strip()

    if not t:
        return None

    tu = t.upper()
    try:
        if tu.startswith("0X"):
            return sign * int(tu[2:], 16)
        if tu.startswith("0B") and all(c in "01_" for c in tu[2:]):
            return sign * int(tu[2:].replace("_", ""), 2)
        if tu.endswith("H") and tu[0].isdigit():
            return sign * int(tu[:-1].replace("_", ""), 16)
        if tu.endswith("B") and all(c in "01_" for c in tu[:-1]) and len(tu) > 1:
            return sign * int(tu[:-1].replace("_", ""), 2)
        if (tu.endswith("O") or tu.endswith("Q")) and all(c in "01234567_" for c in tu[:-1]) and len(tu) > 1:
            return sign * int(tu[:-1].replace("_", ""), 8)
        if tu.endswith("D") and tu[:-1].isdigit():
            return sign * int(tu[:-1], 10)
        if t.isdigit():
            return sign * int(t, 10)
    except ValueError:
        return None
    return None


def eval_const_expr(
    expr: str,
    constants: Dict[str, int],
    variables: Dict[str, VariableInfo],
    cur_offset: int = 0,
) -> Optional[int]:
    """Evaluate simple constant arithmetic expressions like `10 + 2`, `$ - msg`, `OFFSET arr + 2`, `SIZE arr`."""
    s = expr.strip()
    if not s:
        return None
    num = parse_number(s)
    if num is not None:
        return num

    # Replace OFFSET/LENGTH/SIZE/TYPE unary operators
    def repl_unary(m: re.Match) -> str:
        op = m.group(1).upper()
        name = m.group(2).upper()
        if name in variables:
            v = variables[name]
            if op == "OFFSET":
                return str(v.offset)
            if op == "SEG":
                return str(v.segment)
            if op == "TYPE":
                return str(v.elem_size)
            if op == "LENGTH":
                return str(v.count)
            if op == "SIZE":
                return str(v.byte_length)
        return m.group(0)

    s2 = re.sub(r"\b(OFFSET|SEG|TYPE|LENGTH|SIZE)\s+([A-Za-z_@.$?][A-Za-z0-9_@.$?]*)", repl_unary, s, flags=re.IGNORECASE)

    # Tokenize into literals, identifiers, operators
    toks = re.findall(r"'[^']*'|\"[^\"]*\"|\$|[A-Za-z0-9_@.?]+|[+\-*/()]", s2)
    if not toks:
        return None
    out: List[str] = []
    for tok in toks:
        if tok in "+-*/()":
            out.append("//" if tok == "/" else tok)
            continue
        if tok == "$":
            out.append(str(cur_offset))
            continue
        n = parse_number(tok)
        if n is not None:
            out.append(str(n))
            continue
        u = tok.upper()
        if u in constants:
            out.append(str(constants[u]))
            continue
        if u in variables:
            out.append(str(variables[u].offset))
            continue
        return None

    py_expr = " ".join(out)
    # Safe check: only digits, spaces, operators
    if not re.fullmatch(r"[0-9\s+\-*/()]+", py_expr):
        return None
    try:
        val = eval(py_expr, {"__builtins__": {}}, {})
        return int(val)
    except Exception:
        return None


def _encode_data_items(
    items_str: str,
    elem_size: int,
    constants: Dict[str, int],
    variables: Dict[str, VariableInfo],
    cur_offset: int,
    line_no: int,
) -> Tuple[bytearray, int]:
    """Encode DB/DW/DD operand list including DUP(...) and quoted strings."""
    buf = bytearray()
    elem_count = 0
    for item in split_top_level(items_str, ","):
        it = item.strip()
        if not it:
            continue

        # Handle N DUP ( ... )
        dup_m = re.match(r"^(.+?)\s+DUP\s*\((.*)\)$", it, flags=re.IGNORECASE)
        if dup_m:
            cnt_expr = dup_m.group(1).strip()
            inner = dup_m.group(2).strip()
            cnt = eval_const_expr(cnt_expr, constants, variables, cur_offset + len(buf))
            if cnt is None or cnt < 0 or cnt > 65535:
                raise AssemblyError(f"Invalid DUP count: {cnt_expr}", line_no, items_str)
            sub_bytes, sub_cnt = _encode_data_items(inner, elem_size, constants, variables, cur_offset + len(buf), line_no)
            buf.extend(sub_bytes * cnt)
            elem_count += sub_cnt * cnt
            continue

        if it == "?":
            buf.extend(bytes(elem_size))
            elem_count += 1
            continue

        # Quoted string in DB
        if elem_size == 1 and len(it) >= 2 and ((it[0] == "'" and it[-1] == "'") or (it[0] == '"' and it[-1] == '"')):
            sval = it[1:-1]
            # Handle escaped doubled quotes like ''
            q = it[0]
            sval = sval.replace(q + q, q)
            raw = sval.encode("latin-1", errors="replace")
            buf.extend(raw)
            elem_count += len(raw)
            continue

        val = eval_const_expr(it, constants, variables, cur_offset + len(buf))
        if val is None:
            raise AssemblyError(f"Cannot evaluate data initializer: {it}", line_no, items_str)

        if elem_size == 1:
            buf.append(val & 0xFF)
        elif elem_size == 2:
            buf.append(val & 0xFF)
            buf.append((val >> 8) & 0xFF)
        elif elem_size == 4:
            for sh in (0, 8, 16, 24):
                buf.append((val >> sh) & 0xFF)
        elem_count += 1

    return buf, elem_count


def _expand_user_macros(raw_lines: List[Tuple[int, str]]) -> List[Tuple[int, str]]:
    """Expand user-defined MACRO / ENDM blocks (including LOCAL labels)."""
    macros: Dict[str, Tuple[List[str], List[Tuple[int, str]]]] = {}
    out_lines: List[Tuple[int, str]] = []
    i = 0
    macro_counter = 0

    while i < len(raw_lines):
        line_no, raw = raw_lines[i]
        cleaned = strip_comment(raw).strip()
        # Match: NAME MACRO [arg1, arg2...]
        m = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+MACRO(?:\s+(.*))?$", cleaned, flags=re.IGNORECASE)
        if m:
            mname = m.group(1).upper()
            params = [p.strip() for p in split_top_level(m.group(2) or "", ",")] if m.group(2) else []
            body: List[Tuple[int, str]] = []
            i += 1
            while i < len(raw_lines):
                blno, braw = raw_lines[i]
                bc = strip_comment(braw).strip()
                if re.match(r"^ENDM\b", bc, flags=re.IGNORECASE) or re.match(rf"^{re.escape(mname)}\s+ENDM\b", bc, flags=re.IGNORECASE):
                    i += 1
                    break
                body.append((blno, braw))
                i += 1
            macros[mname] = (params, body)
            continue
        out_lines.append((line_no, raw))
        i += 1

    if not macros:
        return out_lines

    def expand_pass(lines: List[Tuple[int, str]], depth: int = 0) -> List[Tuple[int, str]]:
        nonlocal macro_counter
        if depth > 8:
            return lines
        result: List[Tuple[int, str]] = []
        for lno, raw in lines:
            cleaned = strip_comment(raw).strip()
            if not cleaned:
                result.append((lno, raw))
                continue
            parts = cleaned.split(None, 1)
            head = parts[0].upper()
            if head in macros:
                macro_counter += 1
                params, body = macros[head]
                args = split_top_level(parts[1], ",") if len(parts) > 1 else []
                local_map: Dict[str, str] = {}
                expanded_body: List[Tuple[int, str]] = []
                for blno, braw in body:
                    bc = strip_comment(braw).strip()
                    lm = re.match(r"^LOCAL\s+(.+)$", bc, flags=re.IGNORECASE)
                    if lm:
                        for loc in split_top_level(lm.group(1), ","):
                            local_map[loc.strip()] = f"__m{macro_counter}_{loc.strip()}"
                        continue
                    text = braw
                    for p, a in zip(params, args):
                        text = re.sub(rf"\b{re.escape(p)}\b", a, text)
                    for orig, repl in local_map.items():
                        text = re.sub(rf"\b{re.escape(orig)}\b", repl, text)
                    expanded_body.append((lno, text))
                result.extend(expand_pass(expanded_body, depth + 1))
            else:
                result.append((lno, raw))
        return result

    return expand_pass(out_lines)


def assemble(source: str) -> AssembledProgram:
    """Parse and lay out an emu8086 / 8086 assembly program."""
    raw_lines = [(idx + 1, ln) for idx, ln in enumerate(source.splitlines())]
    lines = _expand_user_macros(raw_lines)

    mode = "COM"
    org = 0x0100
    code_seg = 0x0700
    data_seg = 0x0700
    stack_seg = 0x0700
    is_exe = False
    has_explicit_data_seg = False

    includes: List[str] = []
    defined_helpers: Set[str] = set()
    start_devices: List[str] = []
    directives: List[str] = []
    warnings: List[str] = []

    # First quick scan: detect EXE mode (.MODEL / .DATA / DATA SEGMENT / #make_EXE#)
    for _, raw in lines:
        c = strip_comment(raw).strip()
        cu = c.upper()
        if "#MAKE_EXE#" in cu or ".MODEL" in cu or ".DATA" in cu or ".STACK" in cu:
            is_exe = True
        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*\s+SEGMENT\b", c, flags=re.IGNORECASE):
            is_exe = True
        if "#MAKE_COM#" in cu:
            is_exe = False

    if is_exe:
        mode = "EXE"
        org = 0x0000
        code_seg = 0x0710
        data_seg = 0x0720
        stack_seg = 0x0730
    else:
        mode = "COM"
        org = 0x0100
        code_seg = 0x0700
        data_seg = 0x0700
        stack_seg = 0x0700

    constants: Dict[str, int] = {
        "@DATA": data_seg,
        "TRUE": 1,
        "FALSE": 0,
    }
    variables: Dict[str, VariableInfo] = {}
    labels: Dict[str, int] = {}
    instructions: List[Instruction] = []
    memory_image: Dict[int, bytes] = {}

    cur_section = "CODE"  # "CODE", "DATA", "STACK"
    cur_data_seg = data_seg
    segment_cursors: Dict[int, int] = {data_seg: 0x0000}
    com_data_cursor = 0x0800  # Safe offset inside COM segment for variables (never collides with 0100h code)
    entry_label: Optional[str] = None
    segment_names: Dict[str, int] = {}  # custom SEGMENT name -> segment address
    next_custom_seg = 0x0820

    # First pass for EQU constants so data sizes can reference them
    for lno, raw in lines:
        c = strip_comment(raw).strip()
        if not c:
            continue
        em = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+(?:EQU|=)\s+(.+)$", c, flags=re.IGNORECASE)
        if em:
            name = em.group(1).upper()
            val = eval_const_expr(em.group(2), constants, variables, 0)
            if val is not None:
                constants[name] = val

    # Main parse pass
    pending_pthis = False
    for lno, raw in lines:
        # Check emu8086 special hash directives even inside comments! (e.g. ; #start=LED_Display.exe# or #start=...#)
        for dm in re.finditer(r"#([^#]+)#", raw):
            dbody = dm.group(1).strip()
            directives.append(dbody)
            if dbody.upper().startswith("START="):
                start_devices.append(dbody.split("=", 1)[1].strip())

        c = strip_comment(raw).strip()
        if not c:
            continue
        # Strip pure hash directive tokens on line
        c = re.sub(r"#[^#]+#", "", c).strip()
        if not c:
            continue

        cu = c.upper()

        # INCLUDE directive
        inc_m = re.match(r"^INCLUDE\s+['\"]?([^'\"]+)['\"]?$", c, flags=re.IGNORECASE)
        if inc_m:
            includes.append(inc_m.group(1).strip())
            continue

        # ORG directive
        org_m = re.match(r"^ORG\s+(.+)$", c, flags=re.IGNORECASE)
        if org_m:
            v = eval_const_expr(org_m.group(1), constants, variables, org)
            if v is not None:
                org = v & 0xFFFF
            continue

        # Assembler directives (.MODEL, .STACK, .DATA, .CODE, .STARTUP, .EXIT, ASSUME, NAME, TITLE, PAGE, .8086)
        if re.match(r"^\.(MODEL|8086|186|286|386)\b", cu):
            continue
        if re.match(r"^\.STACK\b", cu):
            cur_section = "STACK"
            continue
        if re.match(r"^\.DATA\b", cu):
            cur_section = "DATA"
            cur_data_seg = data_seg
            has_explicit_data_seg = True
            continue
        if re.match(r"^\.CODE\b", cu):
            cur_section = "CODE"
            continue
        if re.match(r"^\.STARTUP\b", cu):
            cur_section = "CODE"
            instructions.append(Instruction(len(instructions), lno, "MOV AX, @DATA", None, "MOV", ["AX", "@DATA"]))
            instructions.append(Instruction(len(instructions), lno, "MOV DS, AX", None, "MOV", ["DS", "AX"]))
            continue
        if re.match(r"^\.EXIT\b", cu):
            instructions.append(Instruction(len(instructions), lno, "MOV AH, 4Ch", None, "MOV", ["AH", "4Ch"]))
            instructions.append(Instruction(len(instructions), lno, "INT 21h", None, "INT", ["21h"]))
            continue
        if re.match(r"^(ASSUME|NAME|TITLE|PAGE|PUBLIC|EXTRN|EVEN|ALIGN)\b", cu):
            continue

        # SEGMENT / ENDS
        seg_m = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+SEGMENT\b", c, flags=re.IGNORECASE)
        if seg_m:
            sname = seg_m.group(1).upper()
            if "STACK" in sname or "STACK" in cu:
                cur_section = "STACK"
                segment_names[sname] = stack_seg
                constants[sname] = stack_seg
            elif "CODE" in sname or "CSEG" in sname:
                cur_section = "CODE"
                segment_names[sname] = code_seg
                constants[sname] = code_seg
            else:
                cur_section = "DATA"
                has_explicit_data_seg = True
                if sname not in segment_names:
                    assigned_seg = data_seg if (sname == "DATA" or not any(k != "STACK" and k != "CODE" for k in segment_names)) else next_custom_seg
                    if assigned_seg == next_custom_seg:
                        next_custom_seg += 0x0100
                    segment_names[sname] = assigned_seg
                    segment_cursors.setdefault(assigned_seg, 0x0000)
                cur_data_seg = segment_names[sname]
                constants[sname] = cur_data_seg
            continue

        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*\s+ENDS\b", c, flags=re.IGNORECASE) or cu == "ENDS":
            cur_section = "CODE"
            continue

        # END [entry_label]
        end_m = re.match(r"^END(?:\s+([A-Za-z_][A-Za-z0-9_]*))?$", c, flags=re.IGNORECASE)
        if end_m:
            if end_m.group(1):
                entry_label = end_m.group(1).upper()
            break

        # EQU / = (already evaluated in pass 1, re-eval for $-relative constants like len EQU $ - msg!)
        eq_m = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+(?:EQU|=)\s+(.+)$", c, flags=re.IGNORECASE)
        if eq_m:
            name = eq_m.group(1).upper()
            cur_off = segment_cursors.get(cur_data_seg, 0) if (is_exe and cur_section == "DATA") else com_data_cursor
            val = eval_const_expr(eq_m.group(2), constants, variables, cur_off)
            if val is not None:
                constants[name] = val
            continue

        # Built-in emu8086.inc DEFINE_* declarations
        if cu in BUILTIN_DEFINE_MACROS:
            defined_helpers.add(BUILTIN_DEFINE_MACROS[cu])
            continue

        # PROC / ENDP
        proc_m = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+PROC(?:\s+(NEAR|FAR))?$", c, flags=re.IGNORECASE)
        if proc_m:
            pname = proc_m.group(1).upper()
            labels[pname] = len(instructions)
            if pname == "MAIN" and entry_label is None:
                entry_label = "MAIN"
            continue
        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*\s+ENDP\b", c, flags=re.IGNORECASE) or cu == "ENDP":
            continue

        # Leading label(s):  foo: bar: MOV AX, 1
        while True:
            lm = re.match(r"^([A-Za-z_@.][A-Za-z0-9_@.$?]*)\s*:(.*)$", c)
            if not lm:
                break
            potential = lm.group(1)
            rest = lm.group(2).strip()
            # Do not confuse segment override like CS:[SI]
            if potential.upper() in SEG_NAMES:
                break
            labels[potential.upper()] = len(instructions)
            c = rest
            if not c:
                break
        if not c:
            continue

        # Special inline DB immediately after CALL PTHIS
        if pending_pthis and re.match(r"^DB\s+(.+)$", c, flags=re.IGNORECASE):
            db_body = re.match(r"^DB\s+(.+)$", c, flags=re.IGNORECASE).group(1)
            encoded, _ = _encode_data_items(db_body, 1, constants, variables, 0, lno)
            instructions[-1].inline_data = bytes(encoded)
            pending_pthis = False
            continue
        pending_pthis = False

        # Variable declaration: [name] DB/DW/DD values
        var_m = re.match(r"^(?:([A-Za-z_][A-Za-z0-9_]*)\s+)?(DB|DW|DD)\s+(.+)$", c, flags=re.IGNORECASE)
        if var_m:
            vname = var_m.group(1)
            dtype = var_m.group(2).upper()
            vals = var_m.group(3).strip()
            elem_size = {"DB": 1, "DW": 2, "DD": 4}[dtype]

            if cur_section == "STACK":
                continue

            seg = cur_data_seg if (is_exe and cur_section == "DATA") else code_seg
            off = segment_cursors.get(cur_data_seg, 0) if (is_exe and cur_section == "DATA") else com_data_cursor
            encoded, elem_count = _encode_data_items(vals, elem_size, constants, variables, off, lno)
            phys = CPU8086.phys_addr(seg, off)
            memory_image[phys] = bytes(encoded)

            if vname:
                vu = vname.upper()
                variables[vu] = VariableInfo(
                    name=vname,
                    segment=seg,
                    offset=off,
                    elem_size=elem_size,
                    byte_length=len(encoded),
                    count=elem_count,
                    line=lno,
                )
            if is_exe and cur_section == "DATA":
                segment_cursors[cur_data_seg] = (off + len(encoded)) & 0xFFFF
            else:
                com_data_cursor = (com_data_cursor + len(encoded)) & 0xFFFF
            continue

        if cur_section != "CODE":
            continue

        # Built-in emu8086.inc inline macros: PUTC, PRINT, PRINTN, GOTOXY, CURSOROFF, CURSORON
        macro_m = re.match(r"^(PUTC|PRINT|PRINTN|GOTOXY|CURSOROFF|CURSORON)(?:\s+(.*))?$", c, flags=re.IGNORECASE)
        if macro_m:
            mname = macro_m.group(1).upper()
            margs = split_top_level(macro_m.group(2) or "", ",") if macro_m.group(2) else []
            instructions.append(Instruction(len(instructions), lno, c, None, f"__MACRO_{mname}", margs))
            continue

        # Normal 8086 instruction (with optional REP/REPE/REPNE prefix)
        toks = c.split(None, 1)
        first = toks[0].upper()
        rest = toks[1].strip() if len(toks) > 1 else ""
        prefix: Optional[str] = None
        if first in REPEAT_PREFIXES:
            prefix = first
            if not rest:
                raise AssemblyError(f"Repeat prefix '{prefix}' missing string instruction", lno, raw)
            toks2 = rest.split(None, 1)
            mnemonic = toks2[0].upper()
            rest = toks2[1].strip() if len(toks2) > 1 else ""
        else:
            mnemonic = first

        operands = split_top_level(rest, ",") if rest else []
        instr = Instruction(len(instructions), lno, c, prefix, mnemonic, operands)
        instructions.append(instr)

        if mnemonic == "CALL" and operands and operands[0].upper() == "PTHIS":
            pending_pthis = True

    entry_index = 0
    if entry_label and entry_label in labels:
        entry_index = labels[entry_label]
    elif is_exe and "MAIN" in labels:
        entry_index = labels["MAIN"]
    elif "START" in labels:
        entry_index = labels["START"]

    return AssembledProgram(
        mode=mode,
        org=org,
        code_seg=code_seg,
        data_seg=data_seg,
        stack_seg=stack_seg,
        entry_index=entry_index,
        instructions=instructions,
        labels=labels,
        variables=variables,
        constants=constants,
        includes=includes,
        defined_helpers=defined_helpers,
        start_devices=start_devices,
        directives=directives,
        memory_image=memory_image,
        warnings=warnings,
    )
