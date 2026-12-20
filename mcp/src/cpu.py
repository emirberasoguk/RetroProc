"""8086 CPU, Segmented Memory, Flags, Screen Buffer, and emu8086 Virtual I/O Devices."""

from __future__ import annotations
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple


# 8086 Flag bit masks
FLAG_CF = 0x0001  # Carry
FLAG_PF = 0x0004  # Parity
FLAG_AF = 0x0010  # Auxiliary Carry
FLAG_ZF = 0x0040  # Zero
FLAG_SF = 0x0080  # Sign
FLAG_TF = 0x0100  # Trap
FLAG_IF = 0x0200  # Interrupt Enable
FLAG_DF = 0x0400  # Direction
FLAG_OF = 0x0800  # Overflow

REG16_NAMES = ("AX", "BX", "CX", "DX", "SI", "DI", "BP", "SP")
REG8_NAMES = ("AL", "AH", "BL", "BH", "CL", "CH", "DL", "DH")
SEG_NAMES = ("CS", "DS", "SS", "ES")

PARITY_TABLE = [bin(i).count("1") % 2 == 0 for i in range(256)]


def to_signed8(v: int) -> int:
    v &= 0xFF
    return v - 0x100 if v & 0x80 else v


def to_signed16(v: int) -> int:
    v &= 0xFFFF
    return v - 0x10000 if v & 0x8000 else v


@dataclass
class VirtualDevices:
    """Simulates emu8086 built-in virtual hardware devices on I/O ports."""

    ports: bytearray = field(default_factory=lambda: bytearray(65536))
    port_writes: List[Dict[str, object]] = field(default_factory=list)
    led_history: List[int] = field(default_factory=list)
    traffic_history: List[Dict[str, object]] = field(default_factory=list)
    stepper_history: List[Dict[str, object]] = field(default_factory=list)
    stepper_angle: float = 0.0
    stepper_last_phase: Optional[int] = None
    thermometer_temp: int = 25
    heater_on: bool = False
    thermometer_history: List[Dict[str, object]] = field(default_factory=list)
    printer_output: List[str] = field(default_factory=list)
    robot_commands: List[int] = field(default_factory=list)
    robot_last_status: int = 0
    simple_io_writes: List[Tuple[int, int]] = field(default_factory=list)
    vga_retrace_toggle: bool = False
    emulation_kit_lcd: List[str] = field(default_factory=lambda: [" "] * 32)
    emulation_kit_7seg: List[int] = field(default_factory=lambda: [0] * 8)
    emulation_kit_dotmatrix: List[int] = field(default_factory=lambda: [0] * 40)
    emulation_kit_used: bool = False

    # Half-step / full-step phase order for emu8086 Stepper_motor.exe (port 7)
    _STEPPER_SEQ = [0b0001, 0b0011, 0b0010, 0b0110, 0b0100, 0b1100, 0b1000, 0b1001]

    def set_initial_ports(self, initial: Optional[Dict[int, int]] = None) -> None:
        if not initial:
            return
        for port, val in initial.items():
            p = int(port) & 0xFFFF
            v = int(val)
            self.ports[p] = v & 0xFF
            if p == 125:
                self.thermometer_temp = to_signed8(v)

    def read_port(self, port: int, size: int = 8) -> int:
        p = port & 0xFFFF
        if p == 7:
            # Stepper_motor.exe: bit 7 (80h) = ready handshake flag
            return 0x80 | (self.ports[7] & 0x07)
        if p == 125:
            # Thermometer current temperature (signed 8-bit)
            self.ports[125] = self.thermometer_temp & 0xFF
        elif p == 127:
            self.ports[127] = 1 if self.heater_on else 0
        elif p == 11:
            # Robot status: bit 0 = data ready, bit 1 = busy (0=ready), bit 2 = error
            self.ports[11] = self.robot_last_status
        elif p == 986:
            # VGA_STATE.exe toggles port 986 (0x03DA) between 0xFF and 0x00
            self.vga_retrace_toggle = not self.vga_retrace_toggle
            self.ports[986] = 0xFF if self.vga_retrace_toggle else 0x00
        if size == 16:
            lo = self.ports[p]
            hi = self.ports[(p + 1) & 0xFFFF]
            return lo | (hi << 8)
        return self.ports[p]

    def write_port(self, port: int, value: int, size: int = 8, step: int = 0) -> None:
        p = port & 0xFFFF
        if size == 16:
            self.ports[p] = value & 0xFF
            self.ports[(p + 1) & 0xFFFF] = (value >> 8) & 0xFF
            val_eff = value & 0xFFFF
        else:
            self.ports[p] = value & 0xFF
            val_eff = value & 0xFF

        self.port_writes.append({"step": step, "port": p, "size": size, "value": val_eff})

        if p == 199:
            signed_val = to_signed16(val_eff) if size == 16 else to_signed8(val_eff)
            self.led_history.append(signed_val)
        elif p == 4:
            # emu8086 Traffic_Lights.exe: 16-bit word on port 4
            # Bits 0..2: West (R,Y,G), 3..5: South, 6..8: East, 9..11: North (approx; store exact bitmask + decoded)
            word = self.ports[4] | (self.ports[5] << 8)
            self.traffic_history.append({
                "step": step,
                "word_hex": f"{word:04X}h",
                "word_bin": f"{word:012b}",
                "lights": self._decode_traffic(word),
            })
        elif p == 7:
            nibble = val_eff & 0x0F
            if nibble in self._STEPPER_SEQ:
                idx = self._STEPPER_SEQ.index(nibble)
                if self.stepper_last_phase is not None:
                    diff = (idx - self.stepper_last_phase) % 8
                    if diff in (1, 2):
                        self.stepper_angle = (self.stepper_angle + diff * 11.25) % 360.0
                    elif diff in (6, 7):
                        self.stepper_angle = (self.stepper_angle - (8 - diff) * 11.25) % 360.0
                self.stepper_last_phase = idx
            self.stepper_history.append({
                "step": step,
                "coils_bin": f"{nibble:04b}",
                "angle_deg": round(self.stepper_angle, 2),
            })
        elif p == 127:
            self.heater_on = bool(val_eff & 1)
            # Gentle simulated thermal response so thermostat loops can converge
            if self.heater_on:
                self.thermometer_temp = min(125, self.thermometer_temp + 2)
            else:
                self.thermometer_temp = max(-50, self.thermometer_temp - 1)
            self.ports[125] = self.thermometer_temp & 0xFF
            self.thermometer_history.append({
                "step": step,
                "heater": "ON" if self.heater_on else "OFF",
                "temp_c": self.thermometer_temp,
            })
        elif p == 130:
            if (val_eff & 0xFF) != 0:
                ch = chr(val_eff & 0xFF) if 32 <= (val_eff & 0xFF) <= 126 or (val_eff & 0xFF) in (10, 13, 9) else f"\\x{val_eff & 0xFF:02x}"
                self.printer_output.append(ch)
            # Printer.exe clears port 130 back to 0 after consuming byte so polling loops don't hang
            self.ports[130] = 0
        elif p == 9:
            cmd = val_eff & 0xFF
            self.robot_commands.append(cmd)
            if cmd == 4:  # examine
                self.ports[10] = 0  # empty in front
                self.robot_last_status = 0x01  # bit 0 = data ready
            else:
                self.robot_last_status = 0x00
        elif p in (110, 112):
            self.simple_io_writes.append((p, val_eff))
        elif 0x2000 <= p <= 0x2027:
            self.emulation_kit_used = True
            self.emulation_kit_dotmatrix[p - 0x2000] = val_eff & 0x7F
        elif 0x2030 <= p <= 0x2037:
            self.emulation_kit_used = True
            self.emulation_kit_7seg[p - 0x2030] = val_eff & 0xFF
        elif 0x2040 <= p <= 0x205F:
            self.emulation_kit_used = True
            b = val_eff & 0xFF
            self.emulation_kit_lcd[p - 0x2040] = chr(b) if 32 <= b <= 126 else " "

    @staticmethod
    def _decode_traffic(word: int) -> Dict[str, str]:
        # Standard emu8086 Traffic_Lights.exe bit mapping (4 directions x 3 bits: R/Y/G)
        def fmt(bits: int) -> str:
            parts = []
            if bits & 0b001:
                parts.append("R")
            if bits & 0b010:
                parts.append("Y")
            if bits & 0b100:
                parts.append("G")
            return "+".join(parts) or "OFF"

        return {
            "bottom_to_top_0_2": fmt((word >> 0) & 7),
            "right_to_left_3_5": fmt((word >> 3) & 7),
            "top_to_bottom_6_8": fmt((word >> 6) & 7),
            "left_to_right_9_11": fmt((word >> 9) & 7),
        }

    def summary(self) -> Dict[str, object]:
        out: Dict[str, object] = {}
        if self.led_history:
            out["led_display_port_199"] = {
                "last_value": self.led_history[-1],
                "history": self.led_history[-20:],
            }
        if self.traffic_history:
            out["traffic_lights_port_4"] = self.traffic_history[-15:]
        if self.stepper_history:
            out["stepper_motor_port_7"] = {
                "final_angle_deg": round(self.stepper_angle, 2),
                "steps_recorded": len(self.stepper_history),
                "last_events": self.stepper_history[-12:],
            }
        if self.thermometer_history:
            out["thermometer_ports_125_127"] = {
                "final_temp_c": self.thermometer_temp,
                "heater": "ON" if self.heater_on else "OFF",
                "events": self.thermometer_history[-15:],
            }
        if self.printer_output:
            out["printer_port_130"] = "".join(self.printer_output)
        if self.robot_commands:
            out["robot_port_9"] = self.robot_commands[-20:]
        if self.simple_io_writes:
            out["simple_io_ports_110_112"] = self.simple_io_writes[-20:]
        if self.emulation_kit_used:
            out["emulation_kit"] = {
                "lcd_row1": "".join(self.emulation_kit_lcd[:16]),
                "lcd_row2": "".join(self.emulation_kit_lcd[16:]),
                "seven_seg_hex": [f"{b:02X}h" for b in self.emulation_kit_7seg],
                "dot_matrix_nonzero_cols": sum(1 for b in self.emulation_kit_dotmatrix if b),
            }
        if not out and self.port_writes:
            out["raw_port_writes"] = self.port_writes[-20:]
        return out


class ScreenBuffer:
    """80x25 Text Mode + 320x200 VGA Pixel tracking."""

    def __init__(self, cols: int = 80, rows: int = 25) -> None:
        self.cols = cols
        self.rows = rows
        self.mode = 0x03
        self.cursor_row = 0
        self.cursor_col = 0
        self.grid: List[List[str]] = [[" " for _ in range(cols)] for _ in range(rows)]
        self.attrs: List[List[int]] = [[0x07 for _ in range(cols)] for _ in range(rows)]
        self.stdout_stream: List[str] = []
        self.pixels: Dict[Tuple[int, int], int] = {}

    def clear(self) -> None:
        self.grid = [[" " for _ in range(self.cols)] for _ in range(self.rows)]
        self.attrs = [[0x07 for _ in range(self.cols)] for _ in range(self.rows)]
        self.cursor_row = 0
        self.cursor_col = 0

    def put_char(self, ch_code: int, attr: int = 0x07, advance: bool = True) -> None:
        code = ch_code & 0xFF
        if code == 13:  # CR
            self.cursor_col = 0
            return
        if code == 10:  # LF
            self.stdout_stream.append("\n")
            self.cursor_row += 1
            if self.cursor_row >= self.rows:
                self.scroll_up(1)
                self.cursor_row = self.rows - 1
            return
        if code == 8:  # Backspace
            if self.cursor_col > 0:
                self.cursor_col -= 1
            if self.stdout_stream:
                self.stdout_stream.pop()
            return
        if code == 7:  # Bell
            return
        if code == 9:  # Tab
            spaces = 4 - (self.cursor_col % 4)
            for _ in range(spaces):
                self.put_char(ord(" "), attr, advance=True)
            return

        ch = chr(code) if 32 <= code <= 126 else (chr(code) if code >= 128 else " ")
        self.stdout_stream.append(ch)
        if 0 <= self.cursor_row < self.rows and 0 <= self.cursor_col < self.cols:
            self.grid[self.cursor_row][self.cursor_col] = ch
            self.attrs[self.cursor_row][self.cursor_col] = attr
        if advance:
            self.cursor_col += 1
            if self.cursor_col >= self.cols:
                self.cursor_col = 0
                self.cursor_row += 1
                if self.cursor_row >= self.rows:
                    self.scroll_up(1)
                    self.cursor_row = self.rows - 1

    def scroll_up(self, lines: int, attr: int = 0x07) -> None:
        if lines <= 0 or lines >= self.rows:
            self.clear()
            return
        self.grid = self.grid[lines:] + [[" " for _ in range(self.cols)] for _ in range(lines)]
        self.attrs = self.attrs[lines:] + [[attr for _ in range(self.cols)] for _ in range(lines)]

    def get_stdout(self) -> str:
        return "".join(self.stdout_stream)

    def render_text_screen(self) -> str:
        lines = ["".join(row).rstrip() for row in self.grid]
        while lines and not lines[-1]:
            lines.pop()
        return "\n".join(lines)


class CPU8086:
    """8086 Processor state with 1MB segmented memory and accurate flag arithmetic."""

    def __init__(self, initial_ports: Optional[Dict[int, int]] = None) -> None:
        self.regs: Dict[str, int] = {
            "AX": 0, "BX": 0, "CX": 0, "DX": 0,
            "SI": 0, "DI": 0, "BP": 0, "SP": 0xFFFE,
            "CS": 0x0700, "DS": 0x0700, "SS": 0x0700, "ES": 0x0700,
            "IP": 0x0100,
        }
        self.flags: int = FLAG_IF | 0x0002  # Bit 1 always 1 on 8086, IF=1 default in emu8086
        self.memory: bytearray = bytearray(0x100000)  # 1 MB addressable memory
        self.screen = ScreenBuffer()
        self.devices = VirtualDevices()
        self.devices.set_initial_ports(initial_ports)
        self.halted: bool = False
        self.exit_code: Optional[int] = None
        self.step_count: int = 0
        self.stdin_queue: List[int] = []

    # ---- Register Access ----
    def get_reg(self, name: str) -> int:
        n = name.upper()
        if n in self.regs:
            return self.regs[n] & 0xFFFF
        if n == "AL":
            return self.regs["AX"] & 0xFF
        if n == "AH":
            return (self.regs["AX"] >> 8) & 0xFF
        if n == "BL":
            return self.regs["BX"] & 0xFF
        if n == "BH":
            return (self.regs["BX"] >> 8) & 0xFF
        if n == "CL":
            return self.regs["CX"] & 0xFF
        if n == "CH":
            return (self.regs["CX"] >> 8) & 0xFF
        if n == "DL":
            return self.regs["DX"] & 0xFF
        if n == "DH":
            return (self.regs["DX"] >> 8) & 0xFF
        raise KeyError(f"Unknown register: {name}")

    def set_reg(self, name: str, value: int) -> None:
        n = name.upper()
        if n in self.regs:
            self.regs[n] = value & 0xFFFF
            return
        v8 = value & 0xFF
        if n == "AL":
            self.regs["AX"] = (self.regs["AX"] & 0xFF00) | v8
        elif n == "AH":
            self.regs["AX"] = (self.regs["AX"] & 0x00FF) | (v8 << 8)
        elif n == "BL":
            self.regs["BX"] = (self.regs["BX"] & 0xFF00) | v8
        elif n == "BH":
            self.regs["BX"] = (self.regs["BX"] & 0x00FF) | (v8 << 8)
        elif n == "CL":
            self.regs["CX"] = (self.regs["CX"] & 0xFF00) | v8
        elif n == "CH":
            self.regs["CX"] = (self.regs["CX"] & 0x00FF) | (v8 << 8)
        elif n == "DL":
            self.regs["DX"] = (self.regs["DX"] & 0xFF00) | v8
        elif n == "DH":
            self.regs["DX"] = (self.regs["DX"] & 0x00FF) | (v8 << 8)
        else:
            raise KeyError(f"Unknown register: {name}")

    # ---- Flags ----
    def get_flag(self, mask: int) -> bool:
        return bool(self.flags & mask)

    def set_flag(self, mask: int, val: bool) -> None:
        if val:
            self.flags |= mask
        else:
            self.flags &= ~mask

    def flags_dict(self) -> Dict[str, int]:
        return {
            "CF": int(self.get_flag(FLAG_CF)),
            "ZF": int(self.get_flag(FLAG_ZF)),
            "SF": int(self.get_flag(FLAG_SF)),
            "OF": int(self.get_flag(FLAG_OF)),
            "PF": int(self.get_flag(FLAG_PF)),
            "AF": int(self.get_flag(FLAG_AF)),
            "IF": int(self.get_flag(FLAG_IF)),
            "DF": int(self.get_flag(FLAG_DF)),
        }

    def update_szp(self, result: int, bits: int) -> None:
        mask = 0xFF if bits == 8 else 0xFFFF
        sign_bit = 0x80 if bits == 8 else 0x8000
        res = result & mask
        self.set_flag(FLAG_ZF, res == 0)
        self.set_flag(FLAG_SF, bool(res & sign_bit))
        self.set_flag(FLAG_PF, PARITY_TABLE[res & 0xFF])

    def update_add_flags(self, a: int, b: int, carry_in: int, bits: int, update_cf: bool = True) -> int:
        mask = 0xFF if bits == 8 else 0xFFFF
        sign_bit = 0x80 if bits == 8 else 0x8000
        a &= mask
        b &= mask
        full = a + b + carry_in
        res = full & mask
        if update_cf:
            self.set_flag(FLAG_CF, full > mask)
        self.set_flag(FLAG_AF, ((a & 0x0F) + (b & 0x0F) + carry_in) > 0x0F)
        # Signed overflow: same sign inputs produced opposite sign output
        self.set_flag(FLAG_OF, bool((~(a ^ b) & (a ^ res)) & sign_bit))
        self.update_szp(res, bits)
        return res

    def update_sub_flags(self, a: int, b: int, borrow_in: int, bits: int, update_cf: bool = True) -> int:
        mask = 0xFF if bits == 8 else 0xFFFF
        sign_bit = 0x80 if bits == 8 else 0x8000
        a &= mask
        b &= mask
        full = a - b - borrow_in
        res = full & mask
        if update_cf:
            self.set_flag(FLAG_CF, full < 0)
        self.set_flag(FLAG_AF, ((a & 0x0F) - (b & 0x0F) - borrow_in) < 0)
        # Signed overflow: different sign inputs, result sign differs from a
        self.set_flag(FLAG_OF, bool(((a ^ b) & (a ^ res)) & sign_bit))
        self.update_szp(res, bits)
        return res

    def update_logic_flags(self, result: int, bits: int) -> int:
        mask = 0xFF if bits == 8 else 0xFFFF
        res = result & mask
        self.set_flag(FLAG_CF, False)
        self.set_flag(FLAG_OF, False)
        self.set_flag(FLAG_AF, False)
        self.update_szp(res, bits)
        return res

    # ---- Segmented Memory (20-bit physical = (seg << 4) + off) ----
    @staticmethod
    def phys_addr(seg: int, off: int) -> int:
        return (((seg & 0xFFFF) << 4) + (off & 0xFFFF)) & 0xFFFFF

    def read_u8(self, seg: int, off: int) -> int:
        return self.memory[self.phys_addr(seg, off)]

    def write_u8(self, seg: int, off: int, val: int) -> None:
        self.memory[self.phys_addr(seg, off)] = val & 0xFF

    def read_u16(self, seg: int, off: int) -> int:
        lo = self.read_u8(seg, off)
        hi = self.read_u8(seg, (off + 1) & 0xFFFF)
        return lo | (hi << 8)

    def write_u16(self, seg: int, off: int, val: int) -> None:
        self.write_u8(seg, off, val & 0xFF)
        self.write_u8(seg, (off + 1) & 0xFFFF, (val >> 8) & 0xFF)

    # ---- Stack ----
    def push16(self, val: int) -> None:
        sp = (self.regs["SP"] - 2) & 0xFFFF
        self.regs["SP"] = sp
        self.write_u16(self.regs["SS"], sp, val & 0xFFFF)

    def pop16(self) -> int:
        sp = self.regs["SP"]
        val = self.read_u16(self.regs["SS"], sp)
        self.regs["SP"] = (sp + 2) & 0xFFFF
        return val

    def snapshot(self) -> Dict[str, object]:
        return {
            "registers": {k: f"{v:04X}h ({v})" for k, v in self.regs.items()},
            "registers_raw": dict(self.regs),
            "flags": self.flags_dict(),
        }
