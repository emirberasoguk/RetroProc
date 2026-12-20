use std::fs;
use std::path::Path;

use retroproc_core::assembler::assemble;
use retroproc_core::cpu::disassembler::disassemble_one;

const MYBUILD_DIR: &str =
    "/home/emir/.var/app/com.usebottles.bottles/data/bottles/bottles/Emu8086/drive_c/emu8086/MyBuild";

fn assert_matches_mybuild(asm_file: &str, bin_file: &str) {
    let asm_path = Path::new(MYBUILD_DIR).join(asm_file);
    let bin_path = Path::new(MYBUILD_DIR).join(bin_file);
    if !asm_path.exists() || !bin_path.exists() {
        eprintln!(
            "Skipping local Bottles oracle test (not installed on this machine): {:?}",
            asm_path
        );
        return;
    }
    let source = fs::read_to_string(&asm_path).expect("read asm");
    let expected = fs::read(&bin_path).expect("read expected binary");

    let res = assemble(&source);
    assert!(
        res.ok,
        "Rust assembler failed on {}: {:?}",
        asm_file, res.errors
    );
    if res.binary != expected {
        let min_len = res.binary.len().min(expected.len());
        let diffs: Vec<(usize, u8, u8)> = (0..min_len)
            .filter(|&i| res.binary[i] != expected[i])
            .take(12)
            .map(|i| (i, res.binary[i], expected[i]))
            .collect();
        let first_diff = diffs.first().map(|d| d.0);
        panic!(
            "Byte mismatch for {} (bin {}): rust len={} vs real len={}, diffs={:02X?}\nrust[..]: {:02X?}\nreal[..]: {:02X?}",
            asm_file,
            bin_file,
            res.binary.len(),
            expected.len(),
            diffs,
            &res.binary[first_diff.unwrap_or(0).saturating_sub(4)..(first_diff.unwrap_or(0) + 16).min(res.binary.len())],
            &expected[first_diff.unwrap_or(0).saturating_sub(4)..(first_diff.unwrap_or(0) + 16).min(expected.len())],
        );
    }
}

#[test]
fn oracle_hello_com() {
    // Kept here and not read from MyBuild, where any program named "hello" replaces it.
    const SRC: &str = "name \"hello\"\norg 100h\n\nmov ah, 09h\nmov dx, offset msg\nint 21h\n\nmov ax, 1234h\n\
        mov bx, 0056h\nadd ax, bx\n\nmov ah, 4Ch\nmov al, 0\nint 21h\nmov 4,5\n\n\
        msg db 'Hello from Native Rust Win95 emu8086 v4.08!$'\n";
    // Output of emu8086 v4.08 for SRC.
    let mut real = vec![
        0xB4, 0x09, 0xBA, 0x1A, 0x01, 0xCD, 0x21, 0xB8, 0x34, 0x12, 0xBB, 0x56, 0x00, 0x03, 0xC3, 0xB4, 0x4C, 0xB0,
        0x00, 0xCD, 0x21, 0xC6, 0x06, 0x04, 0x00, 0x05,
    ];
    real.extend(b"Hello from Native Rust Win95 emu8086 v4.08!$");

    // The original takes the number 4 for the address [4]. That is a mistake in the source, so it
    // stays an error here; written as an address, the bytes are the same.
    let res = assemble(SRC);
    assert!(!res.ok && res.errors.iter().all(|e| e.line == 15), "{:?}", res.errors);
    let res = assemble(&SRC.replace("mov 4,5", "mov byte ptr [4],5"));
    assert!(res.ok, "{:?}", res.errors);
    assert_eq!(res.binary, real);
}

#[test]
fn oracle_hi_world_com() {
    assert_matches_mybuild("hi-world.com_.~asm", "hi-world.com_");
}

#[test]
fn oracle_mikro_lab1_com() {
    assert_matches_mybuild("mikro_lab1.com_.~asm", "mikro_lab1.com_");
}

#[test]
fn oracle_test_seg_exe() {
    assert_matches_mybuild("test_seg.exe_.~asm", "test_seg.exe_");
}

#[test]
fn oracle_noname_exe() {
    assert_matches_mybuild("noname.exe_.~asm", "noname.exe_");
}

#[test]
fn oracle_testexe_exe() {
    assert_matches_mybuild("testexe.exe_.~asm", "testexe.exe_");
}

#[test]
fn oracle_led_bin() {
    assert_matches_mybuild("led.bin_.~asm", "led.bin_");
}

#[test]
fn oracle_palindrome_com() {
    assert_matches_mybuild("pali.com_.~asm", "pali.com_");
}

#[test]
fn oracle_traffic_lights_bin() {
    assert_matches_mybuild("traffic.bin_.~asm", "traffic.bin_");
}

#[test]
fn oracle_float_exe() {
    assert_matches_mybuild("float.exe_.~asm", "float.exe_");
}

#[test]
fn fpu_8087_assemble_and_disassemble_roundtrip() {
    let src = r#"
        #MAKE_COM#
        ORG 100h
        FINIT
        FLD1
        FLDPI
        FLDZ
        FABS
        FCHS
        FSQRT
        FSIN
        FCOS
        FPTAN
        FADD ST(0), ST(1)
        FSUB ST(1), ST(0)
        FMULP ST(1), ST(0)
        FDIV ST(0), ST(2)
        FXCH ST(1)
        FTST
        FCOM ST(1)
        FILD WORD PTR [val16]
        FISTP WORD PTR [val16]
        FLD DWORD PTR [val32]
        FSTP QWORD PTR [val64]
        FSTSW AX
        RET
        val16 DW 42
        val32 DD 12345678h
        val64 DD 0, 0
    "#;
    let res = assemble(src);
    assert!(res.ok, "FPU assemble failed: {:?}", res.errors);
    let mut ram = vec![0u8; 0x1000];
    ram[0x100..0x100 + res.binary.len()].copy_from_slice(&res.binary);

    // FINIT -> 9B DB E3 -> wait + fninit
    let ins_wait = disassemble_one(&ram, 0, 0x100);
    assert_eq!(ins_wait.mnemonic, "wait");
    let ins_fninit = disassemble_one(&ram, 0, 0x101);
    assert_eq!(ins_fninit.mnemonic, "fninit");

    let ins_fld1 = disassemble_one(&ram, 0, 0x103);
    assert_eq!(ins_fld1.mnemonic, "fld1");
}

#[test]
fn disassembler_bios_hypercall_and_groups() {
    // BIOS DI 10h: FF FF CD 10
    let mut ram = vec![0u8; 64];
    ram[0] = 0xFF;
    ram[1] = 0xFF;
    ram[2] = 0xCD;
    ram[3] = 0x10;
    let ins = disassemble_one(&ram, 0, 0);
    assert_eq!(ins.text, "BIOS DI 10h");
    assert_eq!(ins.length, 4);
    assert!(ins.is_int);
}

#[test]
fn jcxz_long_jump_offset_bracket_dd_and_named_endm_parity() {
    let src = r#"
        ORG 100h
        PUTC MACRO ch
            MOV AL, ch
        PUTC ENDM
        .data
        buf DB 10, 0, "hello"
        dw_val DD 12345678h
        .code
        MOV DX, OFFSET buf[2]
        MOV W. buf, AL
        MOV W. buf, AX
        MOV AX, dw_val
        MOV DX, [dw_val+2]
        JCXZ far_target
        DB 140 DUP(90h)
    far_target:
        PUTC 'A'
        RET
    "#;
    let res = assemble(src);
    assert!(res.ok, "Assemble failed: {:?}", res.errors);
    // .data in COM emits EB 0B (jumping over 7+4=11 bytes of data to .code)
    assert_eq!(&res.binary[0..2], &[0xEB, 0x0B]);
    // Verify 7-byte JCXZ rewrite (0B C9 75 03 E9 8C 00) exists in binary
    assert!(
        res.binary.windows(5).any(|w| w == [0x0B, 0xC9, 0x75, 0x03, 0xE9]),
        "Expected 7-byte widened JCXZ sequence 0B C9 75 03 E9"
    );
}

#[test]
fn fpu_step_back_and_da_m32_and_disasm() {
    use retroproc_core::cpu::Cpu8086;

    let src = r#"
        ORG 100h
        FINIT
        FLD1
        HLT
    "#;
    let res = assemble(src);
    assert!(res.ok);
    let mut cpu = Cpu8086::new();
    cpu.load_program(&res);
    cpu.step(); // FWAIT
    cpu.step(); // FNINIT
    let top_before = cpu.fpu.top;
    cpu.step(); // FLD1
    assert_ne!(cpu.fpu.top, top_before);
    assert!(cpu.step_back());
    assert_eq!(cpu.fpu.top, top_before, "step_back must restore FPU state");

    // Verify disassembler handles FLDCW / FNSTCW / FNSTSW / FICOM
    let mut ram = vec![0u8; 32];
    ram[0..4].copy_from_slice(&[0xD9, 0x2E, 0x10, 0x01]); // fldcw [0110h]
    assert_eq!(disassemble_one(&ram, 0, 0).mnemonic, "fldcw");
    ram[0..4].copy_from_slice(&[0xDA, 0x16, 0x10, 0x01]); // ficom [0110h]
    assert_eq!(disassemble_one(&ram, 0, 0).mnemonic, "ficom");
}

#[test]
fn assembler_dos_hardening_align_dup_and_expr_depth() {
    // 1. ALIGN 10000h must not panic on u16 truncation divide-by-zero
    let r_align = assemble("org 100h\nalign 10000h\nret\n");
    assert!(r_align.ok);

    // 2. Unbounded DUP must return an error rather than OOM aborting
    let r_dup = assemble("org 100h\ndb 40000000h dup(0)\n");
    assert!(!r_dup.ok);

    // 3. Deep unary expression recursion must not stack-overflow
    let deep = format!("org 100h\ndb {}1\n", "-".repeat(500));
    let r_deep = assemble(&deep);
    assert!(!r_deep.ok);
}

