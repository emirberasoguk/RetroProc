"""Knowledge Base Indexer for Bottles emu8086 Docs, Examples, Devices, Course Notes, and Real Wine CLI."""

from __future__ import annotations
from html.parser import HTMLParser
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from typing import Any, Dict, List, Optional


WINE_PREFIX = Path(os.environ.get("EMU8086_WINE_PREFIX", str(Path.home() / ".var/app/com.usebottles.bottles/data/bottles/bottles/Emu8086")))
WINE_BIN = Path(os.environ.get("EMU8086_WINE_BIN", str(Path.home() / ".var/app/com.usebottles.bottles/data/bottles/runners/soda-11.0-10/bin/wine")))
EMU8086_ROOT = WINE_PREFIX / "drive_c" / "emu8086"
EMU8086_DOCS = EMU8086_ROOT / "documentation"
EMU8086_EXAMPLES = EMU8086_ROOT / "examples"
EMU8086_INC = EMU8086_ROOT / "inc"
EMU8086_MYBUILD = EMU8086_ROOT / "MyBuild"
EMU8086_MYSOURCE = EMU8086_ROOT / "MySource"

COURSE_NOTES_DIR = Path(os.environ["RETROPROC_NOTES_DIR"]) if os.environ.get("RETROPROC_NOTES_DIR") else None
MCP_DATA_DIR = Path(os.environ.get("EMU8086_MCP_DATA_DIR", str(Path(__file__).resolve().parent.parent / "data")))


class _TextExtractor(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self._parts: List[str] = []
        self._skip = False

    def handle_starttag(self, tag: str, attrs: list) -> None:
        if tag in ("script", "style"):
            self._skip = True
        elif tag in ("br", "p", "tr", "div", "li", "h1", "h2", "h3", "h4", "hr"):
            self._parts.append("\n")

    def handle_endtag(self, tag: str) -> None:
        if tag in ("script", "style"):
            self._skip = False
        elif tag in ("td", "th"):
            self._parts.append(" | ")

    def handle_data(self, data: str) -> None:
        if not self._skip:
            self._parts.append(data)

    def text(self) -> str:
        raw = "".join(self._parts)
        raw = re.sub(r"[ \t]+", " ", raw)
        raw = re.sub(r"\n{3,}", "\n\n", raw)
        return raw.strip()


def html_to_text(html_content: str) -> str:
    p = _TextExtractor()
    p.feed(html_content)
    return p.text()


def _read_text_safe(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except Exception:
        return path.read_text(encoding="latin-1", errors="replace")


# ---- Verified Virtual Device Specifications (extracted from emu8086 VB6 sources + Emulation_Kit) ----
DEVICE_SPECS: Dict[str, Dict[str, Any]] = {
    "led_display": {
        "name": "LED_Display.exe",
        "directive": "#start=led_display.exe#",
        "ports": {"199": "16-bit signed integer WORD (-32768..+32767) across ports 199..200"},
        "example": "#start=led_display.exe#\norg 100h\nmov ax, 1234\nout 199, ax\nret",
        "notes": "Displays 5 decimal 7-segment digits + minus sign. Use `OUT 199, AX` (16-bit) or `OUT 199, AL` (8-bit).",
    },
    "traffic_lights": {
        "name": "Traffic_Lights.exe",
        "directive": "#start=Traffic_Lights.exe#",
        "ports": {"4": "16-bit WORD (ports 4..5), bits 0..11 control 12 lamps (1=ON, 0=OFF)"},
        "bit_layout": {
            "bits_0_2": "Bottom->Top: bit0=Red, bit1=Yellow, bit2=Green",
            "bits_3_5": "Right->Left: bit3=Red, bit4=Yellow, bit5=Green",
            "bits_6_8": "Top->Bottom: bit6=Red, bit7=Yellow, bit8=Green",
            "bits_9_11": "Left->Right: bit9=Red, bit10=Yellow, bit11=Green",
        },
        "example": "#start=Traffic_Lights.exe#\norg 100h\nmov ax, 0000_0010_0100_1100b\nout 4, ax\nret",
        "notes": "All-red = 0000_0010_0100_1001b (0249h). Cars stop whenever their Green bit (2, 5, 8, 11) is 0.",
    },
    "stepper_motor": {
        "name": "Stepper_motor.exe",
        "directive": "#start=stepper_motor.exe#",
        "ports": {"7": "8-bit BYTE R/W: bits 0..2 = 3 magnets, bit 7 (80h) = ready flag on IN"},
        "sequences": {
            "half_step_cw": ["0000_0001b", "0000_0011b", "0000_0010b", "0000_0110b"],
            "full_step_cw": ["0000_0001b", "0000_0010b", "0000_0100b", "0000_0000b"],
        },
        "example": "#start=stepper_motor.exe#\norg 100h\nwait:\n  in al, 7\n  test al, 10000000b\n  jz wait\nmov al, 00000001b\nout 7, al\nret",
        "notes": "Always poll `IN AL, 7 / TEST AL, 80h / JZ wait` before writing the next step pattern so the motor is ready.",
    },
    "thermometer": {
        "name": "Thermometer.exe",
        "directive": "#start=thermometer.exe#",
        "ports": {
            "125": "IN AL, 125 -> current signed 8-bit temperature (-65..+120 C)",
            "127": "OUT 127, AL -> heater control (bit 0: 1=ON, 0=OFF)",
        },
        "example": "#start=thermometer.exe#\norg 100h\nin al, 125\ncmp al, 60\njl turn_on\nmov al, 0\nout 127, al\njmp done\nturn_on:\nmov al, 1\nout 127, al\ndone:\nret",
        "notes": "Because temperature can be negative, ALWAYS use signed jumps (`JL`, `JG`, `JLE`, `JGE`) after `CMP AL, limit`!",
    },
    "printer": {
        "name": "Printer.exe",
        "directive": "#start=printer.exe#",
        "ports": {"130": "8-bit ASCII char OUT 130, AL; poll IN AL, 130 until AL==0"},
        "control_codes": {"7": "Beep", "9": "4x LF", "12": "Clear page (FF)", "13": "CR"},
        "example": "#start=printer.exe#\norg 100h\nmov al, 'A'\nout 130, al\nret",
        "notes": "Also works with `INT 21h / AH=05h` (DL=char).",
    },
    "robot": {
        "name": "Robot.exe",
        "directive": "#start=robot.exe#",
        "ports": {
            "9": "OUT command: 0=nop, 1=forward, 2=turn left, 3=turn right, 4=examine, 5=lamp ON, 6=lamp OFF",
            "10": "IN sensor data after examine: 0=empty, 7=lamp ON, 8=lamp OFF, 255=wall",
            "11": "IN status: bit0=data ready, bit1=busy, bit2=error",
        },
        "example": "#start=robot.exe#\norg 100h\nmov al, 4\nout 9, al\nin al, 10\nret",
        "notes": "Poll `IN AL, 11 / TEST AL, 2 / JNZ wait` while busy before sending the next command.",
    },
    "simple": {
        "name": "Simple.exe",
        "directive": "#start=simple.exe#",
        "ports": {"110": "8-bit byte R/W", "112": "16-bit word R/W (ports 112..113)"},
        "example": "#start=simple.exe#\norg 100h\nmov al, 55h\nout 110, al\nmov ax, 1234h\nout 112, ax\nret",
        "notes": "General-purpose virtual I/O test bench.",
    },
    "emulation_kit": {
        "name": "Emulation_Kit.exe (Turkish University Lab Kit)",
        "directive": "#start=Emulation_Kit.exe#",
        "ports": {
            "2000h..2027h": "40x7 Dot Matrix Display (40 columns, 1 byte/col, bits 0..6 = rows)",
            "2030h..2037h": "8-digit 7-Segment Display (common cathode: 0=3Fh,1=06h,2=5Bh,3=4Fh,4=66h,5=6Dh,6=7Dh,7=07h,8=7Fh,9=6Fh,-=40h)",
            "2040h..204Fh": "2x16 ASCII LCD Row 1 (16 chars)",
            "2050h..205Fh": "2x16 ASCII LCD Row 2 (16 chars)",
        },
        "example": "org 100h\nmov dx, 2040h\nmov al, 'H'\nout dx, al\nmov dx, 2030h\nmov al, 3Fh ; digit 0\nout dx, al\nret",
        "notes": "Ports >= 2000h exceed 8-bit immediate limit (255), so you MUST load port into DX and use `OUT DX, AL`.",
    },
}


def lookup_instruction(mnemonic: str) -> Dict[str, Any]:
    """Search official Bottles 8086_instruction_set.html for an instruction."""
    mn = mnemonic.strip().upper()
    html_path = EMU8086_DOCS / "8086_instruction_set.html"
    if not html_path.exists():
        return {"found": False, "error": f"Documentation not found at {html_path}"}
    html = _read_text_safe(html_path)
    # emu8086 instruction set uses `<a name="MOV">` or `<b>MOV</b>` rows in a table
    pat = re.compile(rf'<a\s+name=["\']?{re.escape(mn)}["\']?\s*>', re.IGNORECASE)
    m = pat.search(html)
    if not m:
        # Fallback: find `>MNEMONIC<` inside table row
        m = re.search(rf"<tr[^>]*>\s*<td[^>]*>[^<]*\b{re.escape(mn)}\b", html, re.IGNORECASE)
    if not m:
        return {"found": False, "mnemonic": mn, "hint": "Try standard 8086 mnemonics like MOV, ADD, MUL, DIV, CMP, LOOP, LEA, MOVSB, SHL, INT."}

    start = max(0, m.start() - 120)
    # Find end of this <tr>...</tr>
    end_tr = html.find("</tr>", m.end())
    if end_tr == -1:
        end_tr = min(len(html), m.end() + 2500)
    else:
        end_tr += 5
    snippet = html_to_text(html[start:end_tr])
    return {
        "found": True,
        "mnemonic": mn,
        "source": str(html_path),
        "reference": snippet[:3500],
    }


def lookup_interrupt(int_num: str, ah_func: Optional[str] = None) -> Dict[str, Any]:
    """Search official Bottles 8086_bios_and_dos_interrupts.html for INT / AH function."""
    html_path = EMU8086_DOCS / "8086_bios_and_dos_interrupts.html"
    if not html_path.exists():
        return {"found": False, "error": f"Documentation not found at {html_path}"}
    text = html_to_text(_read_text_safe(html_path))

    norm_int = int_num.strip().upper().replace("INT", "").replace("0X", "").strip()
    if not norm_int.endswith("H"):
        norm_int += "H"

    # Split into interrupt sections
    sections = re.split(r"(?=\bINT\s+[0-9A-Fa-f]{2}[hH]\b)", text)
    matches: List[str] = []
    ah_norm = ah_func.strip().upper().replace("AH=", "").replace("0X", "").strip() if ah_func else None
    if ah_norm and not ah_norm.endswith("H"):
        ah_norm += "H"
    if ah_norm and len(ah_norm) == 2:
        ah_norm = "0" + ah_norm

    for sec in sections:
        header = sec[:120].upper()
        if f"INT {norm_int}" not in header:
            continue
        if ah_norm:
            if f"AH = {ah_norm}" in sec.upper() or f"AH={ah_norm}" in sec.upper() or f"/ AH = {ah_norm}" in sec.upper() or f"/{ah_norm}" in sec.upper():
                matches.append(sec.strip())
        else:
            matches.append(sec.strip())

    if not matches and ah_norm:
        # Broader match for just the AH hex digits
        ah_bare = ah_norm.rstrip("H").lstrip("0") or "0"
        for sec in sections:
            if f"INT {norm_int}" in sec[:120].upper() and re.search(rf"AH\s*=\s*0?{re.escape(ah_bare)}h", sec, re.IGNORECASE):
                matches.append(sec.strip())

    combined = "\n\n---\n\n".join(matches)
    return {
        "found": bool(matches),
        "interrupt": f"INT {norm_int}",
        "ah": ah_norm,
        "match_count": len(matches),
        "reference": combined[:6000] if matches else f"No exact match for INT {norm_int} AH={ah_norm}. Available common interrupts: INT 10h, INT 16h, INT 21h, INT 33h, INT 15h, INT 1Ah.",
    }


def lookup_device(device_query: str) -> Dict[str, Any]:
    q = device_query.strip().lower().replace(".exe", "").replace(" ", "_")
    if q in ("all", "list", ""):
        return {"devices": {k: {"name": v["name"], "directive": v["directive"], "ports": v["ports"]} for k, v in DEVICE_SPECS.items()}}
    for k, v in DEVICE_SPECS.items():
        if q in k or q in v["name"].lower():
            return {"found": True, "device": v}
    return {"found": False, "available": list(DEVICE_SPECS.keys())}


def search_examples(query: str, include_code: bool = False, limit: int = 8) -> Dict[str, Any]:
    """Search the 84 official emu8086 examples and emu8086.inc."""
    q = query.strip().lower()
    if not EMU8086_EXAMPLES.exists():
        return {"error": f"Examples directory not found: {EMU8086_EXAMPLES}"}

    # Direct filename check
    exact = EMU8086_EXAMPLES / query.strip()
    if exact.is_file():
        return {"exact_file": exact.name, "path": str(exact), "code": _read_text_safe(exact)[:12000]}
    if q == "emu8086.inc" and (EMU8086_INC / "emu8086.inc").exists():
        return {"exact_file": "emu8086.inc", "path": str(EMU8086_INC / "emu8086.inc"), "code": _read_text_safe(EMU8086_INC / "emu8086.inc")[:16000]}

    hits: List[Dict[str, Any]] = []
    terms = [t for t in re.split(r"\s+", q) if t]
    for f in sorted(EMU8086_EXAMPLES.glob("*.asm")):
        text = _read_text_safe(f)
        hay = (f.name + "\n" + text).lower()
        score = sum(3 if t in f.name.lower() else (1 if t in hay else 0) for t in terms) if terms else 1
        if score > 0:
            # Extract first comment lines as description
            desc_lines = [ln.strip() for ln in text.splitlines()[:12] if ln.strip().startswith(";")]
            item: Dict[str, Any] = {
                "file": f.name,
                "score": score,
                "summary": " ".join(desc_lines)[:220],
            }
            if include_code:
                item["code"] = text[:5000]
            hits.append(item)

    hits.sort(key=lambda x: (-x["score"], x["file"]))
    return {"query": query, "total_matches": len(hits), "results": hits[:limit]}


def search_course_notes(query: str, limit: int = 6) -> Dict[str, Any]:
    """Search bundled 8086/emu8086 reference notes and optional user-provided notes directory (RETROPROC_NOTES_DIR)."""
    terms = [t.lower() for t in re.split(r"\s+", query.strip()) if len(t) >= 2]
    search_files: List[Path] = []
    if COURSE_NOTES_DIR and COURSE_NOTES_DIR.exists():
        search_files.extend(sorted(COURSE_NOTES_DIR.rglob("*.md")))
    if MCP_DATA_DIR.exists():
        search_files.extend(sorted(MCP_DATA_DIR.glob("*.md")))

    hits: List[Dict[str, Any]] = []
    for p in search_files:
        if not p.is_file():
            continue
        lines = _read_text_safe(p).splitlines()
        for i, ln in enumerate(lines):
            low = ln.lower()
            if terms and all(t in low for t in terms):
                lo = max(0, i - 2)
                hi = min(len(lines), i + 14)
                hits.append({
                    "file": p.name,
                    "line": i + 1,
                    "excerpt": "\n".join(lines[lo:hi])[:1200],
                })
                if len(hits) >= limit * 3:
                    break
        if len(hits) >= limit * 3:
            break

    # Fallback: match ANY term if strict all-terms returned nothing
    if not hits and terms:
        for p in search_files:
            if not p.is_file():
                continue
            lines = _read_text_safe(p).splitlines()
            for i, ln in enumerate(lines):
                low = ln.lower()
                matched = sum(1 for t in terms if t in low)
                if matched > 0:
                    lo = max(0, i - 1)
                    hi = min(len(lines), i + 10)
                    hits.append({
                        "file": p.name,
                        "line": i + 1,
                        "score": matched,
                        "excerpt": "\n".join(lines[lo:hi])[:900],
                    })
                    if len(hits) >= limit * 3:
                        break
        hits.sort(key=lambda x: -x.get("score", 0))

    return {"query": query, "matches": hits[:limit]}


def assemble_with_real_emu8086(source: str, filename: str = "mcp_check.asm") -> Dict[str, Any]:
    """Verify assembly against the REAL emu8086.exe v4.08 inside Bottles via `emu8086 /a`."""
    emu_exe = EMU8086_ROOT / "emu8086.exe"
    if not emu_exe.exists() or not WINE_BIN.exists():
        return {"ok": False, "error": "Bottles emu8086.exe or Wine runner not found."}

    safe_name = re.sub(r"[^A-Za-z0-9_.-]", "_", filename)
    if not safe_name.lower().endswith(".asm"):
        safe_name += ".asm"
    stem = Path(safe_name).stem

    # Put temp source inside drive_c/emu8086/mcp_tmp/
    tmp_dir = EMU8086_ROOT / "_mcp_tmp_asm"
    tmp_dir.mkdir(exist_ok=True)
    src_path = tmp_dir / safe_name
    # Convert to CRLF for emu8086.exe
    crlf_src = source.replace("\r\n", "\n").replace("\n", "\r\n")
    src_path.write_text(crlf_src, encoding="latin-1", errors="replace")

    before_files = set(EMU8086_MYBUILD.iterdir()) if EMU8086_MYBUILD.exists() else set()
    log_path = EMU8086_MYBUILD / "_emu8086_log.txt"
    old_log = _read_text_safe(log_path) if log_path.exists() else None

    env = dict(os.environ)
    env["WINEPREFIX"] = str(WINE_PREFIX)
    env["WINEDEBUG"] = "-all"

    try:
        proc = subprocess.run(
            [str(WINE_BIN), str(emu_exe), "/a", r"c:\emu8086\_mcp_tmp_asm"],
            env=env,
            capture_output=True,
            text=True,
            timeout=15,
        )
        new_log = _read_text_safe(log_path) if log_path.exists() else ""
        list_text = ""
        symbol_text = ""
        binary_size = 0
        created = []
        if EMU8086_MYBUILD.exists():
            for f in EMU8086_MYBUILD.iterdir():
                if f.name.lower().startswith(stem.lower() + "."):
                    created.append(f.name)
                    if f.name.endswith(".list"):
                        list_text = _read_text_safe(f)[:6000]
                    elif f.name.endswith(".symbol"):
                        symbol_text = _read_text_safe(f)[:3000]
                    elif f.name.endswith((".com_", ".exe_", ".bin_")):
                        binary_size = f.stat().st_size

        has_error = "ERROR:" in new_log.upper() or (binary_size == 0 and "STATUS: ASSEMBLED" not in new_log.upper())
        return {
            "ok": not has_error,
            "return_code": proc.returncode,
            "binary_size_bytes": binary_size,
            "emu8086_log": new_log.strip(),
            "listing_preview": list_text[:2500],
            "symbols": symbol_text[:1500],
            "stderr": proc.stderr.strip()[:500],
            "note": "Verified directly against real Bottles emu8086.exe v4.08 (`/a` batch assembler)." if binary_size > 0 or new_log else "emu8086.exe /a requires an active X11/Wayland display.",
        }
    except subprocess.TimeoutExpired:
        return {"ok": False, "error": "emu8086.exe /a timed out after 15s."}
    finally:
        # Clean temporary source and generated MyBuild test artifacts so user's MyBuild stays tidy
        shutil.rmtree(tmp_dir, ignore_errors=True)
        if EMU8086_MYBUILD.exists():
            for f in list(EMU8086_MYBUILD.iterdir()):
                if f not in before_files and f.name.lower().startswith(stem.lower() + "."):
                    try:
                        f.unlink()
                    except OSError:
                        pass
        if old_log is None and log_path.exists() and log_path not in before_files:
            try:
                log_path.unlink()
            except OSError:
                pass


def export_to_bottles(source: str, filename: str, subfolder: str = "MySource") -> Dict[str, Any]:
    """Save an .asm file directly into Bottles C:\\emu8086\\<subfolder>\\ with Windows CRLF."""
    safe_name = re.sub(r"[^A-Za-z0-9_.-]", "_", filename)
    if not safe_name.lower().endswith(".asm"):
        safe_name += ".asm"
    target_dir = EMU8086_ROOT / subfolder
    target_dir.mkdir(parents=True, exist_ok=True)
    out_path = target_dir / safe_name
    crlf = source.replace("\r\n", "\n").replace("\n", "\r\n")
    out_path.write_text(crlf, encoding="latin-1", errors="replace")
    return {
        "ok": True,
        "linux_path": str(out_path),
        "emu8086_windows_path": f"C:\\emu8086\\{subfolder}\\{safe_name}",
        "bytes": out_path.stat().st_size,
    }
