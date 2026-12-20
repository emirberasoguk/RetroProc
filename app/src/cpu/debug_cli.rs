use crate::cpu::disassembler::{disassemble_one, disassemble_range};
use crate::cpu::Cpu8086;
use crate::types::{flag_masks, hex2, hex4, phys_addr, CpuStatus, SymbolEntry};

const FLAG_TABLE: [(&str, u16); 9] = [
    ("CF", flag_masks::CF),
    ("PF", flag_masks::PF),
    ("AF", flag_masks::AF),
    ("ZF", flag_masks::ZF),
    ("SF", flag_masks::SF),
    ("TF", flag_masks::TF),
    ("IF", flag_masks::IF),
    ("DF", flag_masks::DF),
    ("OF", flag_masks::OF),
];

fn parse_numeric(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u32::from_str_radix(rest, 16).ok();
    }
    if let Some(rest) = s.strip_suffix('h').or_else(|| s.strip_suffix('H')) {
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_hexdigit()) {
            return u32::from_str_radix(rest, 16).ok();
        }
    }
    if let Some(rest) = s.strip_suffix('b').or_else(|| s.strip_suffix('B')) {
        if !rest.is_empty() && rest.chars().all(|c| c == '0' || c == '1') {
            return u32::from_str_radix(rest, 2).ok();
        }
    }
    if s.chars().all(|c| c.is_ascii_hexdigit()) {
        return u32::from_str_radix(s, 16).ok();
    }
    None
}

fn parse_seg_or_val(tok: &str, cpu: &Cpu8086) -> Option<u16> {
    let u = tok.trim().to_ascii_uppercase();
    let r = &cpu.regs;
    let v = match u.as_str() {
        "AX" => r.ax,
        "BX" => r.bx,
        "CX" => r.cx,
        "DX" => r.dx,
        "SP" => r.sp,
        "BP" => r.bp,
        "SI" => r.si,
        "DI" => r.di,
        "CS" => r.cs,
        "DS" => r.ds,
        "ES" => r.es,
        "SS" => r.ss,
        "IP" => r.ip,
        "AL" => r.ax & 0xFF,
        "AH" => (r.ax >> 8) & 0xFF,
        "BL" => r.bx & 0xFF,
        "BH" => (r.bx >> 8) & 0xFF,
        "CL" => r.cx & 0xFF,
        "CH" => (r.cx >> 8) & 0xFF,
        "DL" => r.dx & 0xFF,
        "DH" => (r.dx >> 8) & 0xFF,
        _ => return parse_numeric(&u).map(|n| (n & 0xFFFF) as u16),
    };
    Some(v)
}

fn parse_hex_or_sym(
    token: &str,
    cpu: &Cpu8086,
    symbols: Option<&[SymbolEntry]>,
    default_seg: u16,
) -> Option<(u16, u16)> {
    let t = token.trim();
    if t.is_empty() {
        return None;
    }

    if let Some(syms) = symbols {
        if let Some(sym) = syms.iter().find(|s| s.name.eq_ignore_ascii_case(t)) {
            return Some((sym.segment, sym.offset));
        }
    }

    if let Some(colon_idx) = t.find(':') {
        let left = t[..colon_idx].trim();
        let right = t[colon_idx + 1..].trim();
        let seg = parse_seg_or_val(left, cpu)?;
        let off = parse_seg_or_val(right, cpu)?;
        return Some((seg, off));
    }

    let off = parse_seg_or_val(t, cpu)?;
    Some((default_seg, off))
}

fn format_flags_line(flags: u16) -> String {
    let parts = [
        if (flags & flag_masks::OF) != 0 { "OV" } else { "NV" },
        if (flags & flag_masks::DF) != 0 { "DN" } else { "UP" },
        if (flags & flag_masks::IF) != 0 { "EI" } else { "DI" },
        if (flags & flag_masks::SF) != 0 { "NG" } else { "PL" },
        if (flags & flag_masks::ZF) != 0 { "ZR" } else { "NZ" },
        if (flags & flag_masks::AF) != 0 { "AC" } else { "NA" },
        if (flags & flag_masks::PF) != 0 { "PE" } else { "PO" },
        if (flags & flag_masks::CF) != 0 { "CY" } else { "NC" },
    ];
    parts.join(" ")
}

fn format_registers(cpu: &Cpu8086) -> String {
    let r = &cpu.regs;
    let next = disassemble_one(&cpu.ram, r.cs, r.ip);
    let bytes_hex: String = next.bytes.iter().map(|&b| hex2(b)).collect();
    let padded_bytes = format!("{:<14}", bytes_hex);
    format!(
        "AX={}  BX={}  CX={}  DX={}  SP={}  BP={}  SI={}  DI={}\n\
         DS={}  ES={}  SS={}  CS={}  IP={}   {}  FLAGS={}\n\
         {}:{} {} {}",
        hex4(r.ax), hex4(r.bx), hex4(r.cx), hex4(r.dx),
        hex4(r.sp), hex4(r.bp), hex4(r.si), hex4(r.di),
        hex4(r.ds), hex4(r.es), hex4(r.ss), hex4(r.cs), hex4(r.ip),
        format_flags_line(r.flags), hex4(r.flags),
        hex4(r.cs), hex4(r.ip), padded_bytes, next.text
    )
}

fn format_dump(cpu: &Cpu8086, seg: u16, start_off: u16, length: usize) -> String {
    let mut lines = Vec::new();
    let mut i = 0usize;
    while i < length {
        let off = start_off.wrapping_add(i as u16);
        let mut hex_parts = Vec::with_capacity(16);
        let mut ascii = String::with_capacity(16);
        for j in 0..16usize {
            if i + j >= length {
                break;
            }
            let b = cpu.ram[phys_addr(seg, off.wrapping_add(j as u16))];
            hex_parts.push(hex2(b));
            ascii.push(if (0x20..=0x7E).contains(&b) { b as char } else { '.' });
        }
        let left_len = hex_parts.len().min(8);
        let left_hex = format!("{:<23}", hex_parts[..left_len].join(" "));
        let right_hex = if hex_parts.len() > 8 {
            format!("{:<23}", hex_parts[8..].join(" "))
        } else {
            format!("{:<23}", "")
        };
        lines.push(format!("{}:{}  {}-{}  {}", hex4(seg), hex4(off), left_hex, right_hex, ascii));
        i += 16;
    }
    lines.join("\n")
}

fn status_str(status: CpuStatus) -> &'static str {
    match status {
        CpuStatus::Ready => "ready",
        CpuStatus::Running => "running",
        CpuStatus::Paused => "paused",
        CpuStatus::WaitingKey => "waiting_key",
        CpuStatus::Halted => "halted",
        CpuStatus::Error => "error",
    }
}

pub fn execute_debug_command(cpu: &mut Cpu8086, cmd_line: &str) -> String {
    execute_debug_command_with_symbols(cpu, cmd_line, None)
}

pub fn execute_debug_command_with_symbols(
    cpu: &mut Cpu8086,
    cmd_line: &str,
    symbols: Option<&[SymbolEntry]>,
) -> String {
    let trimmed = cmd_line.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let op = tokens[0].to_ascii_lowercase();
    let args = &tokens[1..];

    match op.as_str() {
        "help" | "?" => [
            "emu8086 Debug CLI Commands:",
            "  d [addr] [len]    Dump memory (hex + ASCII)",
            "  r [reg [val]]     Show or modify register",
            "  rf [flag [0|1]]   Show or modify flags (CF,PF,AF,ZF,SF,TF,IF,DF,OF)",
            "  t [count]         Single-step trace",
            "  p [count]         Proceed / step over CALL & LOOP",
            "  c [steps]         Continue execution (alias: g)",
            "  sb                Step back one instruction",
            "  u [addr]          Disassemble 16 instructions",
            "  i <port>          Read byte from I/O port",
            "  iw <port>         Read word from I/O port",
            "  o <port> <val>    Write byte to I/O port",
            "  ow <port> <val>   Write word to I/O port",
            "  help              Show this help",
        ]
        .join("\n"),

        "d" => {
            let mut seg = cpu.regs.ds;
            let mut off = 0u16;
            let mut len = 128usize;
            if args.is_empty() {
                if let Some((c_seg, c_off)) = cpu.debug_dump_cursor {
                    seg = c_seg;
                    off = c_off;
                }
            } else {
                let Some((p_seg, p_off)) = parse_hex_or_sym(args[0], cpu, symbols, cpu.regs.ds) else {
                    return format!("Error: invalid address '{}'", args[0]);
                };
                seg = p_seg;
                off = p_off;
                if let Some(len_arg) = args.get(1) {
                    if let Some(l) = parse_numeric(len_arg) {
                        if l > 0 {
                            len = (l as usize).min(1024);
                        }
                    }
                }
            }
            cpu.debug_dump_cursor = Some((seg, off.wrapping_add(len as u16)));
            format_dump(cpu, seg, off, len)
        }

        "u" => {
            let mut seg = cpu.regs.cs;
            let mut off = cpu.regs.ip;
            if args.is_empty() {
                if let Some((c_seg, c_off)) = cpu.debug_unasm_cursor {
                    seg = c_seg;
                    off = c_off;
                }
            } else {
                let Some((p_seg, p_off)) = parse_hex_or_sym(args[0], cpu, symbols, cpu.regs.cs) else {
                    return format!("Error: invalid address '{}'", args[0]);
                };
                seg = p_seg;
                off = p_off;
            }
            let list = disassemble_range(&cpu.ram, seg, off, 16);
            if let Some(last) = list.last() {
                cpu.debug_unasm_cursor = Some((seg, last.offset.wrapping_add(last.length as u16)));
            }
            list.iter()
                .map(|ins| {
                    let bytes_str: String = ins.bytes.iter().map(|&b| hex2(b)).collect();
                    format!(
                        "{}:{} {:<14} {}",
                        hex4(ins.segment),
                        hex4(ins.offset),
                        bytes_str,
                        ins.text
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }

        "r" => {
            if args.is_empty() {
                return format_registers(cpu);
            }
            let reg_expr = args.join(" ");
            let (reg_name, val_str): (String, Option<String>) = if let Some(eq_idx) = reg_expr.find('=') {
                (
                    reg_expr[..eq_idx].trim().to_ascii_lowercase(),
                    Some(reg_expr[eq_idx + 1..].trim().to_string()),
                )
            } else {
                (
                    args[0].to_ascii_lowercase(),
                    args.get(1).map(|s| s.to_string()),
                )
            };

            let reg_slot: &mut u16 = match reg_name.as_str() {
                "ax" => &mut cpu.regs.ax,
                "bx" => &mut cpu.regs.bx,
                "cx" => &mut cpu.regs.cx,
                "dx" => &mut cpu.regs.dx,
                "sp" => &mut cpu.regs.sp,
                "bp" => &mut cpu.regs.bp,
                "si" => &mut cpu.regs.si,
                "di" => &mut cpu.regs.di,
                "cs" => &mut cpu.regs.cs,
                "ds" => &mut cpu.regs.ds,
                "es" => &mut cpu.regs.es,
                "ss" => &mut cpu.regs.ss,
                "ip" => &mut cpu.regs.ip,
                "flags" => &mut cpu.regs.flags,
                _ => return format!("Error: unknown register '{}'", reg_name),
            };

            if let Some(vs) = val_str {
                let Some(val) = parse_numeric(&vs) else {
                    return format!("Error: invalid value '{}'", vs);
                };
                *reg_slot = (val & 0xFFFF) as u16;
            }
            format!("{}={}", reg_name.to_ascii_uppercase(), hex4(*reg_slot))
        }

        "rf" => {
            if args.is_empty() {
                let list = FLAG_TABLE
                    .iter()
                    .map(|(k, m)| format!("{}={}", k, if (cpu.regs.flags & *m) != 0 { 1 } else { 0 }))
                    .collect::<Vec<_>>()
                    .join("  ");
                return format!("{}  (FLAGS={})", list, hex4(cpu.regs.flags));
            }
            let name = args[0].to_ascii_uppercase();
            let Some((_, mask)) = FLAG_TABLE.iter().find(|(k, _)| *k == name) else {
                return format!("Error: unknown flag '{}'", args[0]);
            };
            match args.get(1).copied() {
                None => cpu.regs.flags ^= *mask,
                Some(v) if v == "1" || v.eq_ignore_ascii_case("true") => cpu.regs.flags |= *mask,
                Some(v) if v == "0" || v.eq_ignore_ascii_case("false") => cpu.regs.flags &= !*mask,
                Some(other) => return format!("Error: expected 0 or 1, got '{}'", other),
            }
            format!(
                "{}={}  FLAGS={}",
                name,
                if (cpu.regs.flags & *mask) != 0 { 1 } else { 0 },
                hex4(cpu.regs.flags)
            )
        }

        "t" => {
            let count = args
                .first()
                .and_then(|a| a.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 1000);
            let mut lines = Vec::new();
            for _ in 0..count {
                let res = cpu.step();
                if let Some(ex) = res.executed {
                    lines.push(format!("{}:{} {}", hex4(ex.segment), hex4(ex.offset), ex.text));
                }
                if matches!(res.status, CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey) {
                    let err_suffix = res
                        .error
                        .as_deref()
                        .map(|e| format!(": {}", e))
                        .unwrap_or_default();
                    lines.push(format!("[CPU {}{}]", status_str(res.status), err_suffix));
                    break;
                }
            }
            lines.push(format_registers(cpu));
            lines.join("\n")
        }

        "p" => {
            let count = args
                .first()
                .and_then(|a| a.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 1000);
            let mut lines = Vec::new();
            for _ in 0..count {
                let res = cpu.step_over();
                if let Some(ex) = res.executed {
                    lines.push(format!("{}:{} {}", hex4(ex.segment), hex4(ex.offset), ex.text));
                }
                if matches!(res.status, CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey) {
                    let err_suffix = res
                        .error
                        .as_deref()
                        .map(|e| format!(": {}", e))
                        .unwrap_or_default();
                    lines.push(format!("[CPU {}{}]", status_str(res.status), err_suffix));
                    break;
                }
            }
            lines.push(format_registers(cpu));
            lines.join("\n")
        }

        "c" | "g" => {
            let steps = args
                .first()
                .and_then(|a| a.parse::<usize>().ok())
                .unwrap_or(10000)
                .max(1);
            let res = cpu.run_batch(steps);
            let err_suffix = res
                .error
                .as_deref()
                .map(|e| format!(": {}", e))
                .unwrap_or_default();
            format!(
                "[CPU {} after {} total steps{}]\n{}",
                status_str(res.status),
                cpu.step_count,
                err_suffix,
                format_registers(cpu)
            )
        }

        "sb" => {
            if !cpu.step_back() {
                return "No step-back history available.".to_string();
            }
            format!("Stepped back.\n{}", format_registers(cpu))
        }

        "i" => {
            let Some(p_arg) = args.first() else {
                return "Usage: i <port>".to_string();
            };
            let Some(port) = parse_numeric(p_arg) else {
                return format!("Error: invalid port '{}'", p_arg);
            };
            let p16 = (port & 0xFFFF) as u16;
            let val = cpu.port_bus.read_byte(p16);
            format!("IN [{}] -> {}h ({})", hex4(p16), hex2(val), val)
        }

        "iw" => {
            let Some(p_arg) = args.first() else {
                return "Usage: iw <port>".to_string();
            };
            let Some(port) = parse_numeric(p_arg) else {
                return format!("Error: invalid port '{}'", p_arg);
            };
            let p16 = (port & 0xFFFF) as u16;
            let val = cpu.port_bus.read_word(p16);
            format!("INW [{}] -> {}h ({})", hex4(p16), hex4(val), val)
        }

        "o" => {
            if args.len() < 2 {
                return "Usage: o <port> <val>".to_string();
            }
            let (Some(port), Some(val)) = (parse_numeric(args[0]), parse_numeric(args[1])) else {
                return "Error: invalid port or value".to_string();
            };
            let p16 = (port & 0xFFFF) as u16;
            let v8 = (val & 0xFF) as u8;
            cpu.port_bus.write_byte(p16, v8);
            format!("OUT [{}] <- {}h", hex4(p16), hex2(v8))
        }

        "ow" => {
            if args.len() < 2 {
                return "Usage: ow <port> <val>".to_string();
            }
            let (Some(port), Some(val)) = (parse_numeric(args[0]), parse_numeric(args[1])) else {
                return "Error: invalid port or value".to_string();
            };
            let p16 = (port & 0xFFFF) as u16;
            let v16 = (val & 0xFFFF) as u16;
            cpu.port_bus.write_word(p16, v16);
            format!("OUTW [{}] <- {}h", hex4(p16), hex4(v16))
        }

        _ => format!("Unknown debug command '{}'. Type 'help' for commands.", op),
    }
}
