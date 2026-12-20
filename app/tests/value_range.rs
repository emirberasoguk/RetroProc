//! Values that do not fit. The lists are the answers of the original emu8086 v4.08.
use retroproc_core::assembler::assemble;

fn source(line: &str) -> String {
    let data = if line.starts_with("v ") { format!("ret\n{line}\n") } else { format!("{line}\nret\n") };
    format!("org 100h\n{data}v2 db 1\nK equ 300\n")
}

#[test]
fn values_that_do_not_fit_are_errors() {
    for line in [
        "mov bl, 5000", "mov bl, 256", "mov bl, -129", "mov bl, -256", "add bl, 5000", "add al, 300",
        "add al, -200", "cmp ah, 300", "test al, 300", "and cl, 256", "mov bx, 70000", "mov bx, 65536",
        "mov bx, -32769", "mov bx, -65535", "add ax, 70000", "mov b.[200h], 5000", "mov w.[200h], 70000",
        "add b.[200h], 300", "test b.[200h], 300", "out 300, al", "in al, 256", "int 256", "shl al, 256",
        "ret 65536", "push 70000", "push -32769", "mov bl, 250+10", "mov bl, offset v2", "mov bl, 0FFFFh",
        "mov bl, 0-300", "mov bl, K", "mov bl, 10*30", "mov bx, 40000+40000", "mov v2, 300", "cmp v2, 300",
        "add v2, 0FFFFh", "cmp b.[bx], -129", "add w.[200h], -40000", "mov ax, [70000]", "mov ax, [bx+70000]",
        "v db 300", "v db 256", "v db -129", "v db 1, 300", "v db 3 dup(300)", "v db K", "v db 10*30",
        "v dw 65536", "v dw -32769", "v dw 2 dup(70000)", "aam 300",
    ] {
        let res = assemble(&source(line));
        assert!(!res.ok, "{line} was accepted");
        assert!(res.errors[0].message.contains("bits"), "{line}: {}", res.errors[0].message);
    }
}

#[test]
fn values_at_the_limits_are_accepted() {
    for (line, bytes) in [
        ("mov bl, 255", &[0xb3, 0xff][..]),
        ("mov bl, -128", &[0xb3, 0x80]),
        ("mov bx, 65535", &[0xbb, 0xff, 0xff]),
        ("mov bx, -32768", &[0xbb, 0x00, 0x80]),
        ("mov [200h], 300", &[0xc7, 0x06, 0x00, 0x02, 0x2c, 0x01]),
        ("add [200h], 300", &[0x81, 0x06, 0x00, 0x02, 0x2c, 0x01]),
        ("mov [bx], -200", &[0xc7, 0x07, 0x38, 0xff]),
        ("cmp b.[bx], -128", &[0x80, 0x3f, 0x80]),
        ("int -1", &[0xcd, 0xff]),
        ("out -1, al", &[0xe6, 0xff]),
        ("out 255, al", &[0xe6, 0xff]),
        ("ret -2", &[0xc2, 0xfe, 0xff]),
        ("push -1", &[0x6a, 0xff]),
        ("v db -1", &[0xc3, 0xff]),
        ("v db 0FFFFh", &[0xc3, 0xff]),
        ("v db -128", &[0xc3, 0x80]),
        ("v dw -32768", &[0xc3, 0x00, 0x80]),
        ("v dw 65535", &[0xc3, 0xff, 0xff]),
        // Only here, not in the original: NOT and LOW work on numbers.
        ("and al, not 80h", &[0x24, 0x7f]),
        ("mov ax, not 8000h", &[0xb8, 0xff, 0x7f]),
        ("mov bl, low 1234h", &[0xb3, 0x34]),
    ] {
        let res = assemble(&source(line));
        assert!(res.ok, "{line}: {:?}", res.errors);
        assert!(res.binary.starts_with(bytes), "{line}: {:02x?}", &res.binary[..bytes.len().min(res.binary.len())]);
    }
}
