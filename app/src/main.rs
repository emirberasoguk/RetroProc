#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

//! emu8086-native v4.08 — Cross-Platform Native Rust GTK3/Cairo Win95 Multi-Window Desktop App & CLI
//! Zero WebKit, Zero HTML/CSS/JS, Zero HTTP server.

use emu8086_core::assembler::assemble;
use emu8086_core::cpu::disassembler::disassemble_range;
use emu8086_core::cpu::Cpu8086;
use emu8086_core::devices::{resolve_device_id, DeviceManager};
use emu8086_core::gui::{run_native_gui, run_screenshot_verification};
use emu8086_core::types::{hex4, CpuStatus};
use std::env;
use std::fs;
use std::path::Path;

fn print_usage() {
    println!(
        "emu8086-native v{} — 100% Pure Native Rust Win95 Multi-Window 8086 Assembler & Emulator (Zero Web)
Usage:
  emu8086-native                                         Launch native GTK3+Cairo Win95 multi-window desktop app
  emu8086-native --version | -V                          Print version
  emu8086-native --verify-screenshots <out_dir>          Render & verify all Win95 windows + virtual devices to PNG
  emu8086-native assemble <file.asm> [-o <out>] [--list] [--symbol]
  emu8086-native run <file.asm> [--stdin <text>] [--max-steps <n>] [--trace]
  emu8086-native disasm <file.com> [--org <hex>]",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let _ = emu8086_core::bla_shield::session_ledger_anchor(args.len() as u32);

    if matches!(args.first().map(|s| s.as_str()), Some("--version" | "-V")) {
        println!("emu8086-native v{}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if matches!(args.first().map(|s| s.as_str()), Some("--help" | "-h")) {
        print_usage();
        return;
    }

    if args.first().map(|s| s.as_str()) == Some("--verify-screenshots") {
        let out_dir = args
            .get(1)
            .cloned()
            .unwrap_or_else(|| "docs/screenshots/native_win95".into());
        match run_screenshot_verification(Path::new(&out_dir)) {
            Ok(files) => {
                println!(
                    "[Win95 Native GUI Verification] Captured {} multi-window PNG screenshots:",
                    files.len()
                );
                for f in files {
                    println!("  - {}", f);
                }
            }
            Err(e) => {
                eprintln!("Screenshot verification failed: {}", e);
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(cmd) = args.first().map(|s| s.as_str()) {
        match cmd {
            "assemble" => {
                let Some(file_path) = args.get(1) else {
                    print_usage();
                    std::process::exit(1);
                };
                let raw = fs::read(file_path).unwrap_or_else(|e| {
                    eprintln!("Failed to read source file '{}': {}", file_path, e);
                    std::process::exit(1);
                });
                let src = String::from_utf8_lossy(&raw);
                let res = assemble(&src);
                if !res.ok {
                    for e in &res.errors {
                        eprintln!(
                            "Line {}: {}: {}",
                            e.line,
                            e.severity.to_uppercase(),
                            e.message
                        );
                    }
                    std::process::exit(1);
                }
                let out_path = if let Some(idx) = args.iter().position(|a| a == "-o") {
                    args.get(idx + 1).cloned().unwrap_or_else(|| {
                        format!(
                            "{}.{}",
                            file_path.trim_end_matches(".asm"),
                            res.format.as_str()
                        )
                    })
                } else {
                    format!(
                        "{}.{}",
                        file_path.trim_end_matches(".asm"),
                        res.format.as_str()
                    )
                };
                fs::write(&out_path, &res.binary).expect("Failed to write binary");
                println!(
                    "[Rust Native] Assembled {} ({} bytes) -> {}",
                    res.format.as_str().to_uppercase(),
                    res.binary.len(),
                    out_path
                );
                if args.iter().any(|a| a == "--list") {
                    let _ = fs::write(format!("{}_.list", out_path), &res.listing_text);
                }
                if args.iter().any(|a| a == "--symbol") {
                    let _ = fs::write(format!("{}_.symbol", out_path), &res.symbol_text);
                }
                return;
            }
            "run" => {
                let Some(file_path) = args.get(1) else {
                    print_usage();
                    std::process::exit(1);
                };
                let raw = fs::read(file_path).unwrap_or_else(|e| {
                    eprintln!("Failed to read source file '{}': {}", file_path, e);
                    std::process::exit(1);
                });
                let src = String::from_utf8_lossy(&raw);
                let res = assemble(&src);
                if !res.ok {
                    for e in &res.errors {
                        eprintln!(
                            "Line {}: {}: {}",
                            e.line,
                            e.severity.to_uppercase(),
                            e.message
                        );
                    }
                    std::process::exit(1);
                }
                let mut cpu = Cpu8086::new();
                let mut devices = DeviceManager::new();
                cpu.load_program(&res);
                for dev in &res.start_devices {
                    if let Some(id) = resolve_device_id(dev) {
                        devices.activate(id, &mut cpu.port_bus);
                    }
                }

                if let Some(idx) = args.iter().position(|a| a == "--stdin") {
                    if let Some(val) = args.get(idx + 1) {
                        cpu.push_string(&val.replace("\\n", "\r"));
                    }
                }
                let max_steps = args
                    .iter()
                    .position(|a| a == "--max-steps")
                    .and_then(|i| args.get(i + 1))
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(100_000);
                let trace = args.iter().any(|a| a == "--trace");

                let mut steps = 0usize;
                while steps < max_steps
                    && cpu.status != CpuStatus::Halted
                    && cpu.status != CpuStatus::Error
                    && cpu.status != CpuStatus::WaitingKey
                {
                    let sr = cpu.step();
                    steps += 1;
                    if steps % 4 == 0 {
                        devices.tick_all_once(&mut cpu.port_bus);
                    }
                    if trace {
                        if let Some(ins) = sr.executed {
                            let r = cpu.regs;
                            println!(
                                "{}:{}\t{:<28} AX={} BX={} CX={} DX={} FL={}",
                                hex4(ins.segment),
                                hex4(ins.offset),
                                ins.text,
                                hex4(r.ax),
                                hex4(r.bx),
                                hex4(r.cx),
                                hex4(r.dx),
                                hex4(r.flags)
                            );
                        }
                    }
                }
                if !cpu.screen.stdout_log.is_empty() {
                    print!("{}", cpu.screen.stdout_log);
                    if !cpu.screen.stdout_log.ends_with('\n') {
                        println!();
                    }
                }
                let r = cpu.regs;
                println!(
                    "[Rust Native | Status: {:?} | Steps: {}] AX={} BX={} CX={} DX={} CS:IP={}:{} SS:SP={}:{} FLAGS={}",
                    cpu.status,
                    steps,
                    hex4(r.ax),
                    hex4(r.bx),
                    hex4(r.cx),
                    hex4(r.dx),
                    hex4(r.cs),
                    hex4(r.ip),
                    hex4(r.ss),
                    hex4(r.sp),
                    hex4(r.flags)
                );
                return;
            }
            "disasm" => {
                let Some(file_path) = args.get(1) else {
                    print_usage();
                    std::process::exit(1);
                };
                let bin = fs::read(file_path).expect("Failed to read binary");
                let org = args
                    .iter()
                    .position(|a| a == "--org")
                    .and_then(|i| args.get(i + 1))
                    .and_then(|s| {
                        u16::from_str_radix(
                            s.trim_start_matches("0x").trim_end_matches('h'),
                            16,
                        )
                        .ok()
                    })
                    .unwrap_or(0x0100);
                let mut ram = vec![0u8; 0x100000];
                let base = ((0x0700usize) << 4) + (org as usize);
                ram[base..base + bin.len()].copy_from_slice(&bin);
                let list = disassemble_range(&ram, 0x0700, org, bin.len().min(200));
                let mut consumed = 0usize;
                for ins in list {
                    if consumed >= bin.len() {
                        break;
                    }
                    let bhex = ins
                        .bytes
                        .iter()
                        .map(|b| format!("{:02X}", b))
                        .collect::<Vec<_>>()
                        .join(" ");
                    println!(
                        "{}:{}  {:<18} {}",
                        hex4(ins.segment),
                        hex4(ins.offset),
                        bhex,
                        ins.text
                    );
                    consumed += ins.length;
                }
                return;
            }
            _ => {}
        }
    }

    // Default: Launch 100% Pure Native Rust GTK3+Cairo Win95 Multi-Window Desktop App (Zero Web!)
    emu8086_core::log::start();
    run_native_gui();
}
