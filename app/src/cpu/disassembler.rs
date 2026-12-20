use crate::types::{hex2, hex4, phys_addr, DecodedInstruction};

const REG8: [&str; 8] = ["al", "cl", "dl", "bl", "ah", "ch", "dh", "bh"];
const REG16: [&str; 8] = ["ax", "cx", "dx", "bx", "sp", "bp", "si", "di"];
const SREG: [&str; 4] = ["es", "cs", "ss", "ds"];
const RM16_BASE: [&str; 8] = ["bx+si", "bx+di", "bp+si", "bp+di", "si", "di", "bp", "bx"];
const ALU_OPS: [&str; 8] = ["add", "or", "adc", "sbb", "and", "sub", "xor", "cmp"];
const SHIFT_OPS: [&str; 8] = ["rol", "ror", "rcl", "rcr", "shl", "shr", "sal", "sar"];
const JCC_OPS: [&str; 16] = [
    "jo", "jno", "jb", "jnb", "jz", "jnz", "jbe", "ja",
    "js", "jns", "jp", "jnp", "jl", "jge", "jle", "jg",
];

#[inline]
fn fmt_hex8(v: u8) -> String {
    format!("{}h", hex2(v))
}

#[inline]
fn fmt_hex16(v: u16) -> String {
    format!("{}h", hex4(v))
}

struct Reader<'a> {
    ram: &'a [u8],
    seg: u16,
    cur_off: u16,
    bytes: Vec<u8>,
}

impl<'a> Reader<'a> {
    fn new(ram: &'a [u8], seg: u16, off: u16) -> Self {
        Self {
            ram,
            seg,
            cur_off: off,
            bytes: Vec::with_capacity(8),
        }
    }

    fn read8(&mut self) -> u8 {
        let addr = phys_addr(self.seg, self.cur_off);
        let b = if addr < self.ram.len() { self.ram[addr] } else { 0 };
        self.bytes.push(b);
        self.cur_off = self.cur_off.wrapping_add(1);
        b
    }

    fn read16(&mut self) -> u16 {
        let lo = self.read8() as u16;
        let hi = self.read8() as u16;
        lo | (hi << 8)
    }

    fn peek8(&self, delta: u16) -> u8 {
        let addr = phys_addr(self.seg, self.cur_off.wrapping_add(delta));
        if addr < self.ram.len() { self.ram[addr] } else { 0 }
    }

    fn rel8_target(&mut self) -> String {
        let rel = self.read8() as i8 as i16 as u16;
        fmt_hex16(self.cur_off.wrapping_add(rel))
    }

    fn rel16_target(&mut self) -> String {
        let rel = self.read16();
        fmt_hex16(self.cur_off.wrapping_add(rel))
    }
}

struct ModRmResult {
    reg: usize,
    text: String,
}

fn decode_modrm(
    reader: &mut Reader<'_>,
    is_word: bool,
    seg_override: Option<&str>,
    size_prefix: &str,
) -> ModRmResult {
    let modrm = reader.read8();
    let m = (modrm >> 6) & 3;
    let reg = ((modrm >> 3) & 7) as usize;
    let rm = (modrm & 7) as usize;

    if m == 3 {
        return ModRmResult {
            reg,
            text: (if is_word { REG16[rm] } else { REG8[rm] }).to_string(),
        };
    }

    let seg = match seg_override {
        Some(s) => format!("{}:", s),
        None => String::new(),
    };

    let expr = if m == 0 && rm == 6 {
        let disp16 = reader.read16();
        format!("[{}]", fmt_hex16(disp16))
    } else {
        let base = RM16_BASE[rm];
        if m == 0 {
            format!("[{}]", base)
        } else if m == 1 {
            let d = reader.read8() as i8;
            if d > 0 {
                format!("[{}+{}]", base, fmt_hex8(d as u8))
            } else if d < 0 {
                format!("[{}-{}]", base, fmt_hex8(d.unsigned_abs()))
            } else {
                format!("[{}]", base)
            }
        } else {
            let d16 = reader.read16();
            format!("[{}+{}]", base, fmt_hex16(d16))
        }
    };

    ModRmResult {
        reg,
        text: format!("{}{}{}", size_prefix, seg, expr),
    }
}

pub fn disassemble_one(ram: &[u8], seg: u16, off: u16) -> DecodedInstruction {
    let p_addr = phys_addr(seg, off) as u32;
    let mut reader = Reader::new(ram, seg, off);

    // Recognize emu8086 BIOS hypercall: FF FF CD <int>
    if reader.peek8(0) == 0xFF && reader.peek8(1) == 0xFF && reader.peek8(2) == 0xCD {
        reader.read8();
        reader.read8();
        reader.read8();
        let int_num = reader.read8();
        let operands = format!("DI {}", fmt_hex8(int_num));
        let text = format!("BIOS {}", operands);
        return DecodedInstruction {
            phys_addr: p_addr,
            segment: seg,
            offset: off,
            length: 4,
            bytes: reader.bytes,
            mnemonic: "BIOS".to_string(),
            operands,
            text,
            is_call: false,
            is_int: true,
            is_hlt: false,
            is_ret: false,
        };
    }

    let mut seg_override: Option<&str> = None;
    let mut rep_prefix: Option<&str> = None;
    let mut lock_prefix = false;

    for _ in 0..6 {
        match reader.peek8(0) {
            0x26 => { seg_override = Some("es"); reader.read8(); }
            0x2E => { seg_override = Some("cs"); reader.read8(); }
            0x36 => { seg_override = Some("ss"); reader.read8(); }
            0x3E => { seg_override = Some("ds"); reader.read8(); }
            0xF0 => { lock_prefix = true; reader.read8(); }
            0xF2 => { rep_prefix = Some("repne"); reader.read8(); }
            0xF3 => { rep_prefix = Some("rep"); reader.read8(); }
            _ => break,
        }
    }

    let op = reader.read8();
    let mut mnemonic = String::new();
    let mut operands = String::new();
    let mut is_call = false;
    let mut is_int = false;
    let mut is_hlt = false;
    let mut is_ret = false;

    // Standard ALU 00..3F
    if (op & 0xC0) == 0x00 && (op & 7) < 6 {
        let alu_op = ALU_OPS[((op >> 3) & 7) as usize];
        let mode = op & 7;
        mnemonic = alu_op.to_string();
        match mode {
            0 => {
                let m = decode_modrm(&mut reader, false, seg_override, "");
                operands = format!("{}, {}", m.text, REG8[m.reg]);
            }
            1 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                operands = format!("{}, {}", m.text, REG16[m.reg]);
            }
            2 => {
                let m = decode_modrm(&mut reader, false, seg_override, "");
                operands = format!("{}, {}", REG8[m.reg], m.text);
            }
            3 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                operands = format!("{}, {}", REG16[m.reg], m.text);
            }
            4 => {
                let imm = reader.read8();
                operands = format!("al, {}", fmt_hex8(imm));
            }
            _ => {
                let imm = reader.read16();
                operands = format!("ax, {}", fmt_hex16(imm));
            }
        }
    } else if (0x40..=0x47).contains(&op) {
        mnemonic = "inc".to_string();
        operands = REG16[(op & 7) as usize].to_string();
    } else if (0x48..=0x4F).contains(&op) {
        mnemonic = "dec".to_string();
        operands = REG16[(op & 7) as usize].to_string();
    } else if (0x50..=0x57).contains(&op) {
        mnemonic = "push".to_string();
        operands = REG16[(op & 7) as usize].to_string();
    } else if (0x58..=0x5F).contains(&op) {
        mnemonic = "pop".to_string();
        operands = REG16[(op & 7) as usize].to_string();
    } else if (0x70..=0x7F).contains(&op) {
        mnemonic = JCC_OPS[(op & 0x0F) as usize].to_string();
        operands = reader.rel8_target();
    } else if (0x91..=0x97).contains(&op) {
        mnemonic = "xchg".to_string();
        operands = format!("ax, {}", REG16[(op & 7) as usize]);
    } else if (0xB0..=0xB7).contains(&op) {
        let imm = reader.read8();
        mnemonic = "mov".to_string();
        operands = format!("{}, {}", REG8[(op & 7) as usize], fmt_hex8(imm));
    } else if (0xB8..=0xBF).contains(&op) {
        let imm = reader.read16();
        mnemonic = "mov".to_string();
        operands = format!("{}, {}", REG16[(op & 7) as usize], fmt_hex16(imm));
    } else if (0xD8..=0xDF).contains(&op) {
        let (fpu_mn, fpu_ops) = decode_fpu(&mut reader, op, seg_override);
        mnemonic = fpu_mn;
        operands = fpu_ops;
    } else {
        match op {
            0x06 => { mnemonic = "push".into(); operands = "es".into(); }
            0x07 => { mnemonic = "pop".into(); operands = "es".into(); }
            0x0E => { mnemonic = "push".into(); operands = "cs".into(); }
            0x0F => { mnemonic = "pop".into(); operands = "cs".into(); }
            0x16 => { mnemonic = "push".into(); operands = "ss".into(); }
            0x17 => { mnemonic = "pop".into(); operands = "ss".into(); }
            0x1E => { mnemonic = "push".into(); operands = "ds".into(); }
            0x1F => { mnemonic = "pop".into(); operands = "ds".into(); }
            0x27 => mnemonic = "daa".into(),
            0x2F => mnemonic = "das".into(),
            0x37 => mnemonic = "aaa".into(),
            0x3F => mnemonic = "aas".into(),

            // 80186 instructions
            0x60 => mnemonic = "pusha".into(),
            0x61 => mnemonic = "popa".into(),
            0x62 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "bound".into();
                operands = format!("{}, {}", REG16[m.reg], m.text);
            }
            0x68 => {
                mnemonic = "push".into();
                operands = fmt_hex16(reader.read16());
            }
            0x69 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                let imm = reader.read16();
                mnemonic = "imul".into();
                operands = format!("{}, {}, {}", REG16[m.reg], m.text, fmt_hex16(imm));
            }
            0x6A => {
                let raw = reader.read8();
                let imm16 = raw as i8 as i16 as u16;
                mnemonic = "push".into();
                operands = if raw < 0x80 { fmt_hex8(raw) } else { fmt_hex16(imm16) };
            }
            0x6B => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                let raw = reader.read8();
                let imm16 = raw as i8 as i16 as u16;
                mnemonic = "imul".into();
                let imm_s = if raw < 0x80 { fmt_hex8(raw) } else { fmt_hex16(imm16) };
                operands = format!("{}, {}, {}", REG16[m.reg], m.text, imm_s);
            }
            0x6C => mnemonic = "insb".into(),
            0x6D => mnemonic = "insw".into(),
            0x6E => mnemonic = "outsb".into(),
            0x6F => mnemonic = "outsw".into(),

            // Immediate ALU groups 80..83
            0x80 | 0x82 => {
                let m = decode_modrm(&mut reader, false, seg_override, "byte ptr ");
                let imm = reader.read8();
                mnemonic = ALU_OPS[m.reg].into();
                operands = format!("{}, {}", m.text, fmt_hex8(imm));
            }
            0x81 => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                let imm = reader.read16();
                mnemonic = ALU_OPS[m.reg].into();
                operands = format!("{}, {}", m.text, fmt_hex16(imm));
            }
            0x83 => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                let raw = reader.read8();
                let imm16 = raw as i8 as i16 as u16;
                mnemonic = ALU_OPS[m.reg].into();
                let imm_s = if raw < 0x80 { fmt_hex8(raw) } else { fmt_hex16(imm16) };
                operands = format!("{}, {}", m.text, imm_s);
            }

            0x84 => {
                let m = decode_modrm(&mut reader, false, seg_override, "");
                mnemonic = "test".into();
                operands = format!("{}, {}", m.text, REG8[m.reg]);
            }
            0x85 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "test".into();
                operands = format!("{}, {}", m.text, REG16[m.reg]);
            }
            0x86 => {
                let m = decode_modrm(&mut reader, false, seg_override, "");
                mnemonic = "xchg".into();
                operands = format!("{}, {}", m.text, REG8[m.reg]);
            }
            0x87 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "xchg".into();
                operands = format!("{}, {}", m.text, REG16[m.reg]);
            }
            0x88 => {
                let m = decode_modrm(&mut reader, false, seg_override, "");
                mnemonic = "mov".into();
                operands = format!("{}, {}", m.text, REG8[m.reg]);
            }
            0x89 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "mov".into();
                operands = format!("{}, {}", m.text, REG16[m.reg]);
            }
            0x8A => {
                let m = decode_modrm(&mut reader, false, seg_override, "");
                mnemonic = "mov".into();
                operands = format!("{}, {}", REG8[m.reg], m.text);
            }
            0x8B => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "mov".into();
                operands = format!("{}, {}", REG16[m.reg], m.text);
            }
            0x8C => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "mov".into();
                operands = format!("{}, {}", m.text, SREG[m.reg & 3]);
            }
            0x8D => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "lea".into();
                operands = format!("{}, {}", REG16[m.reg], m.text);
            }
            0x8E => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "mov".into();
                operands = format!("{}, {}", SREG[m.reg & 3], m.text);
            }
            0x8F => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                if m.reg == 0 {
                    mnemonic = "pop".into();
                    operands = m.text;
                } else {
                    mnemonic = "db".into();
                    operands = fmt_hex8(op);
                }
            }

            0x90 => mnemonic = "nop".into(),
            0x98 => mnemonic = "cbw".into(),
            0x99 => mnemonic = "cwd".into(),
            0x9A => {
                let new_off = reader.read16();
                let new_seg = reader.read16();
                mnemonic = "call".into();
                operands = format!("{}:{}", fmt_hex16(new_seg), fmt_hex16(new_off));
                is_call = true;
            }
            0x9B => mnemonic = "wait".into(),
            0x9C => mnemonic = "pushf".into(),
            0x9D => mnemonic = "popf".into(),
            0x9E => mnemonic = "sahf".into(),
            0x9F => mnemonic = "lahf".into(),

            0xA0 => {
                let addr = reader.read16();
                let seg_p = seg_override.map(|s| format!("{}:", s)).unwrap_or_default();
                mnemonic = "mov".into();
                operands = format!("al, {}[{}]", seg_p, fmt_hex16(addr));
            }
            0xA1 => {
                let addr = reader.read16();
                let seg_p = seg_override.map(|s| format!("{}:", s)).unwrap_or_default();
                mnemonic = "mov".into();
                operands = format!("ax, {}[{}]", seg_p, fmt_hex16(addr));
            }
            0xA2 => {
                let addr = reader.read16();
                let seg_p = seg_override.map(|s| format!("{}:", s)).unwrap_or_default();
                mnemonic = "mov".into();
                operands = format!("{}[{}], al", seg_p, fmt_hex16(addr));
            }
            0xA3 => {
                let addr = reader.read16();
                let seg_p = seg_override.map(|s| format!("{}:", s)).unwrap_or_default();
                mnemonic = "mov".into();
                operands = format!("{}[{}], ax", seg_p, fmt_hex16(addr));
            }
            0xA4 => mnemonic = "movsb".into(),
            0xA5 => mnemonic = "movsw".into(),
            0xA6 => mnemonic = "cmpsb".into(),
            0xA7 => mnemonic = "cmpsw".into(),
            0xA8 => { mnemonic = "test".into(); operands = format!("al, {}", fmt_hex8(reader.read8())); }
            0xA9 => { mnemonic = "test".into(); operands = format!("ax, {}", fmt_hex16(reader.read16())); }
            0xAA => mnemonic = "stosb".into(),
            0xAB => mnemonic = "stosw".into(),
            0xAC => mnemonic = "lodsb".into(),
            0xAD => mnemonic = "lodsw".into(),
            0xAE => mnemonic = "scasb".into(),
            0xAF => mnemonic = "scasw".into(),

            // 80186 shift/rotate imm8
            0xC0 => {
                let m = decode_modrm(&mut reader, false, seg_override, "byte ptr ");
                let cnt = reader.read8();
                mnemonic = SHIFT_OPS[m.reg].into();
                operands = format!("{}, {}", m.text, fmt_hex8(cnt));
            }
            0xC1 => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                let cnt = reader.read8();
                mnemonic = SHIFT_OPS[m.reg].into();
                operands = format!("{}, {}", m.text, fmt_hex8(cnt));
            }
            0xC2 => {
                mnemonic = "ret".into();
                operands = fmt_hex16(reader.read16());
                is_ret = true;
            }
            0xC3 => {
                mnemonic = "ret".into();
                is_ret = true;
            }
            0xC4 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "les".into();
                operands = format!("{}, {}", REG16[m.reg], m.text);
            }
            0xC5 => {
                let m = decode_modrm(&mut reader, true, seg_override, "");
                mnemonic = "lds".into();
                operands = format!("{}, {}", REG16[m.reg], m.text);
            }
            0xC6 => {
                let m = decode_modrm(&mut reader, false, seg_override, "byte ptr ");
                let imm = reader.read8();
                mnemonic = "mov".into();
                operands = format!("{}, {}", m.text, fmt_hex8(imm));
            }
            0xC7 => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                let imm = reader.read16();
                mnemonic = "mov".into();
                operands = format!("{}, {}", m.text, fmt_hex16(imm));
            }
            0xC8 => {
                let size = reader.read16();
                let level = reader.read8();
                mnemonic = "enter".into();
                operands = format!("{}, {}", fmt_hex16(size), fmt_hex8(level));
            }
            0xC9 => mnemonic = "leave".into(),
            0xCA => {
                mnemonic = "retf".into();
                operands = fmt_hex16(reader.read16());
                is_ret = true;
            }
            0xCB => {
                mnemonic = "retf".into();
                is_ret = true;
            }
            0xCC => {
                mnemonic = "int".into();
                operands = "03h".into();
                is_int = true;
            }
            0xCD => {
                mnemonic = "int".into();
                operands = fmt_hex8(reader.read8());
                is_int = true;
            }
            0xCE => {
                mnemonic = "into".into();
                is_int = true;
            }
            0xCF => {
                mnemonic = "iret".into();
                is_ret = true;
            }

            // Shifts & Rotates by 1 / CL
            0xD0 => {
                let m = decode_modrm(&mut reader, false, seg_override, "byte ptr ");
                mnemonic = SHIFT_OPS[m.reg].into();
                operands = format!("{}, 1", m.text);
            }
            0xD1 => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                mnemonic = SHIFT_OPS[m.reg].into();
                operands = format!("{}, 1", m.text);
            }
            0xD2 => {
                let m = decode_modrm(&mut reader, false, seg_override, "byte ptr ");
                mnemonic = SHIFT_OPS[m.reg].into();
                operands = format!("{}, cl", m.text);
            }
            0xD3 => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                mnemonic = SHIFT_OPS[m.reg].into();
                operands = format!("{}, cl", m.text);
            }
            0xD4 => {
                let base = reader.read8();
                mnemonic = "aam".into();
                if base != 0x0A {
                    operands = fmt_hex8(base);
                }
            }
            0xD5 => {
                let base = reader.read8();
                mnemonic = "aad".into();
                if base != 0x0A {
                    operands = fmt_hex8(base);
                }
            }
            0xD6 => mnemonic = "salc".into(),
            0xD7 => mnemonic = "xlatb".into(),

            0xE0 => { mnemonic = "loopnz".into(); operands = reader.rel8_target(); }
            0xE1 => { mnemonic = "loopz".into(); operands = reader.rel8_target(); }
            0xE2 => { mnemonic = "loop".into(); operands = reader.rel8_target(); }
            0xE3 => { mnemonic = "jcxz".into(); operands = reader.rel8_target(); }
            0xE4 => { mnemonic = "in".into(); operands = format!("al, {}", fmt_hex8(reader.read8())); }
            0xE5 => { mnemonic = "in".into(); operands = format!("ax, {}", fmt_hex8(reader.read8())); }
            0xE6 => { mnemonic = "out".into(); operands = format!("{}, al", fmt_hex8(reader.read8())); }
            0xE7 => { mnemonic = "out".into(); operands = format!("{}, ax", fmt_hex8(reader.read8())); }
            0xE8 => {
                mnemonic = "call".into();
                operands = reader.rel16_target();
                is_call = true;
            }
            0xE9 => {
                mnemonic = "jmp".into();
                operands = reader.rel16_target();
            }
            0xEA => {
                let new_off = reader.read16();
                let new_seg = reader.read16();
                mnemonic = "jmp".into();
                operands = format!("{}:{}", fmt_hex16(new_seg), fmt_hex16(new_off));
            }
            0xEB => {
                mnemonic = "jmp".into();
                operands = reader.rel8_target();
            }
            0xEC => { mnemonic = "in".into(); operands = "al, dx".into(); }
            0xED => { mnemonic = "in".into(); operands = "ax, dx".into(); }
            0xEE => { mnemonic = "out".into(); operands = "dx, al".into(); }
            0xEF => { mnemonic = "out".into(); operands = "dx, ax".into(); }

            0xF4 => {
                mnemonic = "hlt".into();
                is_hlt = true;
            }
            0xF5 => mnemonic = "cmc".into(),

            // Group 3 (F6 / F7)
            0xF6 => {
                let m = decode_modrm(&mut reader, false, seg_override, "byte ptr ");
                match m.reg {
                    0 | 1 => {
                        mnemonic = "test".into();
                        operands = format!("{}, {}", m.text, fmt_hex8(reader.read8()));
                    }
                    2 => { mnemonic = "not".into(); operands = m.text; }
                    3 => { mnemonic = "neg".into(); operands = m.text; }
                    4 => { mnemonic = "mul".into(); operands = m.text; }
                    5 => { mnemonic = "imul".into(); operands = m.text; }
                    6 => { mnemonic = "div".into(); operands = m.text; }
                    7 => { mnemonic = "idiv".into(); operands = m.text; }
                    _ => {}
                }
            }
            0xF7 => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                match m.reg {
                    0 | 1 => {
                        mnemonic = "test".into();
                        operands = format!("{}, {}", m.text, fmt_hex16(reader.read16()));
                    }
                    2 => { mnemonic = "not".into(); operands = m.text; }
                    3 => { mnemonic = "neg".into(); operands = m.text; }
                    4 => { mnemonic = "mul".into(); operands = m.text; }
                    5 => { mnemonic = "imul".into(); operands = m.text; }
                    6 => { mnemonic = "div".into(); operands = m.text; }
                    7 => { mnemonic = "idiv".into(); operands = m.text; }
                    _ => {}
                }
            }

            0xF8 => mnemonic = "clc".into(),
            0xF9 => mnemonic = "stc".into(),
            0xFA => mnemonic = "cli".into(),
            0xFB => mnemonic = "sti".into(),
            0xFC => mnemonic = "cld".into(),
            0xFD => mnemonic = "std".into(),

            // Group 4 (FE)
            0xFE => {
                let m = decode_modrm(&mut reader, false, seg_override, "byte ptr ");
                if m.reg == 0 {
                    mnemonic = "inc".into();
                    operands = m.text;
                } else if m.reg == 1 {
                    mnemonic = "dec".into();
                    operands = m.text;
                } else {
                    mnemonic = "db".into();
                    operands = fmt_hex8(op);
                }
            }

            // Group 5 (FF)
            0xFF => {
                let m = decode_modrm(&mut reader, true, seg_override, "word ptr ");
                match m.reg {
                    0 => { mnemonic = "inc".into(); operands = m.text; }
                    1 => { mnemonic = "dec".into(); operands = m.text; }
                    2 => {
                        mnemonic = "call".into();
                        operands = m.text;
                        is_call = true;
                    }
                    3 => {
                        mnemonic = "call".into();
                        let stripped = m.text.strip_prefix("word ptr ").unwrap_or(&m.text);
                        operands = format!("far {}", stripped);
                        is_call = true;
                    }
                    4 => { mnemonic = "jmp".into(); operands = m.text; }
                    5 => {
                        mnemonic = "jmp".into();
                        let stripped = m.text.strip_prefix("word ptr ").unwrap_or(&m.text);
                        operands = format!("far {}", stripped);
                    }
                    6 => { mnemonic = "push".into(); operands = m.text; }
                    _ => {
                        mnemonic = "db".into();
                        operands = fmt_hex8(op);
                    }
                }
            }

            _ => {
                mnemonic = "db".into();
                operands = fmt_hex8(op);
            }
        }
    }

    let mut prefix_parts: Vec<&str> = Vec::new();
    if lock_prefix {
        prefix_parts.push("lock");
    }
    if let Some(rp) = rep_prefix {
        let is_cmp_scan = matches!(op, 0xA6 | 0xA7 | 0xAE | 0xAF);
        if rp == "rep" {
            prefix_parts.push(if is_cmp_scan { "repe" } else { "rep" });
        } else {
            prefix_parts.push("repne");
        }
    }

    let full_mnemonic = if prefix_parts.is_empty() {
        mnemonic
    } else {
        format!("{} {}", prefix_parts.join(" "), mnemonic)
    };
    let text = if operands.is_empty() {
        full_mnemonic.clone()
    } else {
        format!("{} {}", full_mnemonic, operands)
    };

    DecodedInstruction {
        phys_addr: p_addr,
        segment: seg,
        offset: off,
        length: reader.bytes.len(),
        bytes: reader.bytes,
        mnemonic: full_mnemonic,
        operands,
        text,
        is_call,
        is_int,
        is_hlt,
        is_ret,
    }
}

pub fn disassemble_range(
    ram: &[u8],
    seg: u16,
    start_off: u16,
    count: usize,
) -> Vec<DecodedInstruction> {
    let mut result = Vec::with_capacity(count);
    let mut off = start_off;
    for _ in 0..count {
        let ins = disassemble_one(ram, seg, off);
        let len = ins.length as u16;
        result.push(ins);
        off = off.wrapping_add(len);
    }
    result
}

fn decode_fpu(reader: &mut Reader<'_>, op: u8, seg_override: Option<&str>) -> (String, String) {
    let peek_modrm = reader.peek8(0);
    if (peek_modrm & 0xC0) != 0xC0 {
        let size_prefix = match op {
            0xD8 | 0xD9 | 0xDA | 0xDB => "dword ptr ",
            0xDC | 0xDD => "qword ptr ",
            0xDE | 0xDF => "word ptr ",
            _ => "",
        };
        let m = decode_modrm(reader, true, seg_override, size_prefix);
        let mn = match (op, m.reg) {
            (0xD8, 0) | (0xDC, 0) => "fadd",
            (0xD8, 1) | (0xDC, 1) => "fmul",
            (0xD8, 2) | (0xDC, 2) => "fcom",
            (0xD8, 3) | (0xDC, 3) => "fcomp",
            (0xD8, 4) | (0xDC, 4) => "fsub",
            (0xD8, 5) | (0xDC, 5) => "fsubr",
            (0xD8, 6) | (0xDC, 6) => "fdiv",
            (0xD8, 7) | (0xDC, 7) => "fdivr",
            (0xD9, 0) | (0xDD, 0) => "fld",
            (0xD9, 2) | (0xDD, 2) => "fst",
            (0xD9, 3) | (0xDD, 3) => "fstp",
            (0xD9, 5) => "fldcw",
            (0xD9, 7) => "fnstcw",
            (0xDD, 7) => "fnstsw",
            (0xDA, 0) | (0xDE, 0) => "fiadd",
            (0xDA, 1) | (0xDE, 1) => "fimul",
            (0xDA, 2) | (0xDE, 2) => "ficom",
            (0xDA, 3) | (0xDE, 3) => "ficomp",
            (0xDA, 4) | (0xDE, 4) => "fisub",
            (0xDA, 5) | (0xDE, 5) => "fisubr",
            (0xDA, 6) | (0xDE, 6) => "fidiv",
            (0xDA, 7) | (0xDE, 7) => "fidivr",
            (0xDB, 0) | (0xDF, 0) => "fild",
            (0xDB, 2) | (0xDF, 2) => "fist",
            (0xDB, 3) | (0xDF, 3) => "fistp",
            _ => {
                let esc_code = ((op - 0xD8) << 3) | (m.reg as u8);
                return ("esc".into(), format!("{}, {}", fmt_hex8(esc_code), m.text));
            }
        };
        return (mn.into(), m.text);
    }

    let modrm = reader.read8();
    let reg = (modrm >> 3) & 7;
    let rm = modrm & 7;
    let st = format!("st({})", rm);
    match op {
        0xD8 => match reg {
            0 => ("fadd".into(), format!("st(0), {}", st)),
            1 => ("fmul".into(), format!("st(0), {}", st)),
            2 => ("fcom".into(), st),
            3 => ("fcomp".into(), st),
            4 => ("fsub".into(), format!("st(0), {}", st)),
            5 => ("fsubr".into(), format!("st(0), {}", st)),
            6 => ("fdiv".into(), format!("st(0), {}", st)),
            7 => ("fdivr".into(), format!("st(0), {}", st)),
            _ => ("esc".into(), fmt_hex8(modrm)),
        },
        0xD9 => match modrm {
            0xD0 => ("fnop".into(), String::new()),
            0xE0 => ("fchs".into(), String::new()),
            0xE1 => ("fabs".into(), String::new()),
            0xE4 => ("ftst".into(), String::new()),
            0xE5 => ("fxam".into(), String::new()),
            0xE8 => ("fld1".into(), String::new()),
            0xE9 => ("fldl2t".into(), String::new()),
            0xEA => ("fldl2e".into(), String::new()),
            0xEB => ("fldpi".into(), String::new()),
            0xEC => ("fldlg2".into(), String::new()),
            0xED => ("fldln2".into(), String::new()),
            0xEE => ("fldz".into(), String::new()),
            0xF0 => ("f2xm1".into(), String::new()),
            0xF1 => ("fyl2x".into(), String::new()),
            0xF2 => ("fptan".into(), String::new()),
            0xF3 => ("fpatan".into(), String::new()),
            0xF4 => ("fxtract".into(), String::new()),
            0xF5 => ("fprem1".into(), String::new()),
            0xF6 => ("fdecstp".into(), String::new()),
            0xF7 => ("fincstp".into(), String::new()),
            0xF8 => ("fprem".into(), String::new()),
            0xF9 => ("fyl2xp1".into(), String::new()),
            0xFA => ("fsqrt".into(), String::new()),
            0xFB => ("fsincos".into(), String::new()),
            0xFC => ("frndint".into(), String::new()),
            0xFD => ("fscale".into(), String::new()),
            0xFE => ("fsin".into(), String::new()),
            0xFF => ("fcos".into(), String::new()),
            _ => match reg {
                0 => ("fld".into(), st),
                1 => ("fxch".into(), st),
                _ => ("esc".into(), fmt_hex8(modrm)),
            },
        },
        0xDB => match modrm {
            0xE2 => ("fnclex".into(), String::new()),
            0xE3 => ("fninit".into(), String::new()),
            _ => ("esc".into(), fmt_hex8(modrm)),
        },
        0xDC => match reg {
            0 => ("fadd".into(), format!("{}, st(0)", st)),
            1 => ("fmul".into(), format!("{}, st(0)", st)),
            4 => ("fsubr".into(), format!("{}, st(0)", st)),
            5 => ("fsub".into(), format!("{}, st(0)", st)),
            6 => ("fdivr".into(), format!("{}, st(0)", st)),
            7 => ("fdiv".into(), format!("{}, st(0)", st)),
            _ => ("esc".into(), fmt_hex8(modrm)),
        },
        0xDD => match reg {
            0 => ("ffree".into(), st),
            2 => ("fst".into(), st),
            3 => ("fstp".into(), st),
            4 => ("fucom".into(), st),
            5 => ("fucomp".into(), st),
            _ => ("esc".into(), fmt_hex8(modrm)),
        },
        0xDE => match modrm {
            0xD9 => ("fcompp".into(), String::new()),
            _ => match reg {
                0 => ("faddp".into(), format!("{}, st(0)", st)),
                1 => ("fmulp".into(), format!("{}, st(0)", st)),
                4 => ("fsubrp".into(), format!("{}, st(0)", st)),
                5 => ("fsubp".into(), format!("{}, st(0)", st)),
                6 => ("fdivrp".into(), format!("{}, st(0)", st)),
                7 => ("fdivp".into(), format!("{}, st(0)", st)),
                _ => ("esc".into(), fmt_hex8(modrm)),
            },
        },
        0xDF => match modrm {
            0xE0 => ("fnstsw".into(), "ax".into()),
            _ => ("esc".into(), fmt_hex8(modrm)),
        },
        _ => ("esc".into(), fmt_hex8(modrm)),
    }
}
