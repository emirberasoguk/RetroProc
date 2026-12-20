//! Bit-for-bit faithful initialization of emu8086 v4.08 IVT (00000h..003FFh),
//! BDA (00400h..004FFh), and BIOS_ROM (F4000h..FFFFAh).

pub const BIOS_ROM_SEG: u16 = 0xF400;
pub const BIOS_ROM_PHYS: usize = 0xF4000;

struct VectorSpec {
    int_num: u8,
    seg: u16,
    off: u16,
    stub_int: Option<u8>,
}

const EMU8086_IVT_SPECS: &[VectorSpec] = &[
    VectorSpec { int_num: 0x00, seg: 0xF400, off: 0x0170, stub_int: Some(0x00) },
    VectorSpec { int_num: 0x04, seg: 0xF400, off: 0x0180, stub_int: Some(0x04) },
    VectorSpec { int_num: 0x10, seg: 0xF400, off: 0x0190, stub_int: Some(0x10) },
    VectorSpec { int_num: 0x11, seg: 0xF400, off: 0x01D0, stub_int: Some(0x11) },
    VectorSpec { int_num: 0x12, seg: 0xF400, off: 0x01A0, stub_int: Some(0x12) },
    VectorSpec { int_num: 0x13, seg: 0xF400, off: 0x01B0, stub_int: Some(0x13) },
    VectorSpec { int_num: 0x15, seg: 0xF400, off: 0x01E0, stub_int: Some(0x15) },
    VectorSpec { int_num: 0x16, seg: 0xF400, off: 0x01C0, stub_int: Some(0x16) },
    VectorSpec { int_num: 0x17, seg: 0xF400, off: 0x0400, stub_int: Some(0x17) },
    VectorSpec { int_num: 0x19, seg: 0xFFFF, off: 0x0000, stub_int: Some(0x19) },
    VectorSpec { int_num: 0x1A, seg: 0xF400, off: 0x0160, stub_int: Some(0x1A) },
    VectorSpec { int_num: 0x1E, seg: 0xF400, off: 0xAFC7, stub_int: None }, // Diskette Parameter Table
    VectorSpec { int_num: 0x20, seg: 0xF400, off: 0x0150, stub_int: Some(0x20) },
    VectorSpec { int_num: 0x21, seg: 0xF400, off: 0x0200, stub_int: Some(0x21) },
    VectorSpec { int_num: 0x33, seg: 0xF400, off: 0x0300, stub_int: Some(0x33) },
];

pub const DISKETTE_PARAM_TABLE: [u8; 11] = [
    0xDF, 0x02, 0x25, 0x02, 0x12, 0x1B, 0xFF, 0x54, 0xF6, 0x0F, 0x08,
];

fn write_stub(ram: &mut [u8], phys: usize, int_num: u8) {
    ram[phys] = 0xFF;
    ram[phys + 1] = 0xFF;
    ram[phys + 2] = 0xCD;
    ram[phys + 3] = int_num;
    ram[phys + 4] = 0xCF;
}

/// Populate physical RAM (length >= 0x100000) with exact emu8086 v4.08
/// INT_VECT (00000h..00414h), dynamic BDA defaults, and BIOS_ROM (F4000h..FFFFAh).
pub fn initialize_bios_and_ivt(ram: &mut [u8], cols: u16, rows: u16) {
    // 1. Default all 256 IVT entries to F400:0100 (LE: 00 01 00 F4)
    for i in 0..256usize {
        let base = i * 4;
        ram[base] = 0x00;
        ram[base + 1] = 0x01;
        ram[base + 2] = 0x00;
        ram[base + 3] = 0xF4;
    }

    // 2. Write specific IVT vectors and their BIOS_ROM hypercall stubs (FF FF CD <int> CF)
    // Default unhandled stub at F400:0100 -> phys F4100h
    write_stub(ram, 0xF4100, 0xFF);

    for v in EMU8086_IVT_SPECS {
        let base = (v.int_num as usize) * 4;
        ram[base] = (v.off & 0xFF) as u8;
        ram[base + 1] = ((v.off >> 8) & 0xFF) as u8;
        ram[base + 2] = (v.seg & 0xFF) as u8;
        ram[base + 3] = ((v.seg >> 8) & 0xFF) as u8;

        if let Some(stub_int) = v.stub_int {
            let stub_phys = (((v.seg as usize) << 4) + (v.off as usize)) & 0xFFFFF;
            write_stub(ram, stub_phys, stub_int);
        }
    }

    // 3. BIOS_ROM signature & metadata
    ram[0xF4000] = 0xAA;
    ram[0xF4001] = 0x55;

    // "-diskette controller\0\0\0\0" at F400:AFAF (phys FEFAFh)
    let disk_label = b"-diskette controller";
    ram[0xFEFAF..0xFEFAF + disk_label.len()].copy_from_slice(disk_label);
    ram[0xFEFC7..0xFEFC7 + DISKETTE_PARAM_TABLE.len()].copy_from_slice(&DISKETTE_PARAM_TABLE);

    // "reboot" ASCII right after FFFF:0000 stub (phys FFFF5h..FFFFAh)
    let reboot_str = b"reboot";
    ram[0xFFFF5..0xFFFF5 + reboot_str.len()].copy_from_slice(reboot_str);

    // 4. Initial BDA (0040:0000..0084)
    // Equipment word 0040:0010 = 0023h
    ram[0x0410] = 0x23;
    ram[0x0411] = 0x00;
    ram[0x0412] = 0x00;
    // Base memory KB 0040:0013 = 0280h (640 KB)
    ram[0x0413] = 0x80;
    ram[0x0414] = 0x02;

    // Video BDA fields
    ram[0x0449] = 0x03; // current video mode 03h (80x25 text)
    ram[0x044A] = (cols & 0xFF) as u8;
    ram[0x044B] = ((cols >> 8) & 0xFF) as u8;
    ram[0x044E] = 0x00; // active page offset
    ram[0x044F] = 0x00;
    ram[0x0462] = 0x00; // active page 0
    ram[0x0484] = rows.saturating_sub(1) as u8;
}
