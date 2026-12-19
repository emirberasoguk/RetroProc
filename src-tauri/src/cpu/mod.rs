pub mod bios_rom;
pub mod debug_cli;
pub mod disassembler;
pub mod interrupts;

use crate::cpu::bios_rom::initialize_bios_and_ivt;
use crate::cpu::disassembler::disassemble_one;
use crate::cpu::interrupts::{
    dispatch_bios_dos_interrupt, InterruptOutcome, VDriveSnapshot, VirtualDrive, VirtualFloppy,
};
use crate::devices::PortBus;
use crate::types::{
    flag_masks, hex4, phys_addr, AluLastOp, AssemblerResult, CpuStatus, EffectiveAddrPreview,
    FpuState, KeyEvent8086, MouseState, OutputFormat, RegisterState, ScreenState, StackAnnotation,
    StackTag, StepResult,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

const RAM_SIZE: usize = 0x100000; // 20 address lines; FFFF:0010 wraps to 0
const OLD_SNAPSHOT_RAM_SIZE: usize = 0x110000; // states saved by v0.2.0 and older
const MAX_UNDO_FRAMES: usize = 2000;

const fn build_parity_table() -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        let ones = (i as u8).count_ones();
        table[i] = if (ones & 1) == 0 { 1 } else { 0 };
        i += 1;
    }
    table
}

const PARITY_TABLE: [u8; 256] = build_parity_table();

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopCondition {
    pub enabled: bool,
    pub expression: String,
}

#[derive(Debug, Clone)]
struct UndoFrame {
    regs: RegisterState,
    status: CpuStatus,
    error_message: Option<String>,
    exit_code: u8,
    step_count: u64,
    dta_segment: u16,
    dta_offset: u16,
    screen: ScreenState,
    mouse: MouseState,
    fpu: FpuState,
    key_queue: VecDeque<KeyEvent8086>,
    dos_line_buffer: Vec<u8>,
    mem_delta: HashMap<usize, u8>,
    port_delta: HashMap<u16, u8>,
    vdrive_snapshot: Option<VDriveSnapshot>,
}

fn default_cpu_registers() -> RegisterState {
    RegisterState {
        ax: 0,
        bx: 0,
        cx: 0,
        dx: 0,
        sp: 0xFFFE,
        bp: 0,
        si: 0,
        di: 0,
        cs: 0x0100,
        ds: 0x0100,
        es: 0x0100,
        ss: 0x0100,
        ip: 0x0100,
        flags: flag_masks::BASE_8086 | flag_masks::IF,
    }
}

#[derive(Debug, Clone, Copy)]
struct ModRmAddr {
    mod_bits: u8,
    reg: u8,
    rm: u8,
    seg: u16,
    off: u16,
}

pub struct Cpu8086 {
    pub ram: Vec<u8>,
    pub port_bus: PortBus,
    pub vdrive: VirtualDrive,
    pub floppy: VirtualFloppy,

    pub regs: RegisterState,
    pub prev_regs: RegisterState,
    pub status: CpuStatus,
    pub error_message: Option<String>,
    pub exit_code: u8,
    pub step_count: u64,
    pub breakpoints: HashSet<usize>,
    pub watchpoints: HashSet<usize>,
    last_watchpoint_hit: Option<usize>,
    pub last_step_ports: Vec<u16>,
    pub stack_annotations: HashMap<u16, StackAnnotation>,
    pub stop_condition: StopCondition,

    pub dta_segment: u16,
    pub dta_offset: u16,
    pub dos_mem_blocks: Vec<(u16, u16)>,

    pub screen: ScreenState,
    pub mouse: MouseState,

    pub key_queue: VecDeque<KeyEvent8086>,
    pub dos_line_buffer: Vec<u8>,
    pub int21_0c_flushed: bool,
    pub beep_count: u64,

    pub debug_dump_cursor: Option<(u16, u16)>,
    pub debug_unasm_cursor: Option<(u16, u16)>,

    pub last_alu_op: AluLastOp,
    pub fpu: FpuState,

    last_loaded_program: Option<AssemblerResult>,
    undo_history: VecDeque<UndoFrame>,
    active_undo: Option<UndoFrame>,
}

impl Default for Cpu8086 {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu8086 {
    pub fn new() -> Self {
        Self::with_port_bus(PortBus::new())
    }

    pub fn with_port_bus(port_bus: PortBus) -> Self {
        let mut cpu = Self {
            ram: vec![0u8; RAM_SIZE],
            port_bus,
            vdrive: VirtualDrive::new(),
            floppy: VirtualFloppy::new(),
            regs: default_cpu_registers(),
            prev_regs: default_cpu_registers(),
            status: CpuStatus::Ready,
            error_message: None,
            exit_code: 0,
            step_count: 0,
            breakpoints: HashSet::new(),
            watchpoints: HashSet::new(),
            last_watchpoint_hit: None,
            last_step_ports: Vec::new(),
            stack_annotations: HashMap::new(),
            stop_condition: StopCondition::default(),
            dta_segment: 0x0100,
            dta_offset: 0x0080,
            dos_mem_blocks: Vec::new(),
            screen: ScreenState::default(),
            mouse: MouseState::default(),
            key_queue: VecDeque::new(),
            dos_line_buffer: Vec::new(),
            int21_0c_flushed: false,
            beep_count: 0,
            debug_dump_cursor: None,
            debug_unasm_cursor: None,
            last_alu_op: AluLastOp::default(),
            fpu: FpuState::default(),
            last_loaded_program: None,
            undo_history: VecDeque::new(),
            active_undo: None,
        };
        cpu.reset();
        cpu
    }

    pub fn reset(&mut self) {
        self.ram.fill(0);
        self.port_bus.reset();
        self.vdrive.reset();
        self.floppy.reset();
        initialize_bios_and_ivt(&mut self.ram, 80, 25);

        let mut addr = 0xB8000usize;
        while addr < 0xC0000 {
            self.ram[addr] = 0x20;
            self.ram[addr + 1] = 0x07;
            addr += 2;
        }

        self.regs = default_cpu_registers();
        self.prev_regs = self.regs;
        self.status = CpuStatus::Ready;
        self.error_message = None;
        self.exit_code = 0;
        self.step_count = 0;
        self.dta_segment = 0x0100;
        self.dta_offset = 0x0080;
        self.dos_mem_blocks.clear();
        self.screen = ScreenState::default();
        self.mouse = MouseState::default();
        self.key_queue.clear();
        self.dos_line_buffer.clear();
        self.int21_0c_flushed = false;
        self.debug_dump_cursor = None;
        self.debug_unasm_cursor = None;
        self.last_alu_op = AluLastOp::default();
        self.fpu = FpuState::default();
        self.undo_history.clear();
        self.active_undo = None;
        self.last_watchpoint_hit = None;
        self.last_step_ports.clear();
        self.stack_annotations.clear();
    }

    pub fn load_program(&mut self, res: &AssemblerResult) {
        self.last_loaded_program = Some(res.clone());
        self.reset();

        let init = res.initial_registers;
        self.regs = RegisterState {
            ax: init.ax,
            bx: init.bx,
            cx: init.cx,
            dx: init.dx,
            sp: init.sp,
            bp: init.bp,
            si: init.si,
            di: init.di,
            cs: init.cs,
            ds: init.ds,
            es: init.es,
            ss: init.ss,
            ip: init.ip,
            flags: (init.flags & 0x0FD5) | flag_masks::BASE_8086 | flag_masks::IF,
        };
        self.prev_regs = self.regs;

        match res.format {
            OutputFormat::Com => {
                let psp_seg = res.load_segment;
                self.write_phys8(phys_addr(psp_seg, 0x0000), 0xCD);
                self.write_phys8(phys_addr(psp_seg, 0x0001), 0x20);

                let base_phys = phys_addr(res.load_segment, res.load_offset);
                for (i, &b) in res.code_image.iter().enumerate() {
                    self.ram[(base_phys + i) % RAM_SIZE] = b;
                }

                if res.load_offset == 0x0000 && psp_seg == 0x0100 {
                    self.write_phys16(phys_addr(0x0100, 0xFFFE), 0xFF00);
                    self.write_phys8(phys_addr(0x0100, 0xFF00), 0xF4);
                } else {
                    self.write_phys16(phys_addr(self.regs.ss, 0xFFFE), 0x0000);
                }

                self.dta_segment = psp_seg;
                self.dta_offset = 0x0080;
            }
            OutputFormat::Exe => {
                let load_seg = res.load_segment;
                let base_phys = phys_addr(load_seg, 0);
                for (i, &b) in res.code_image.iter().enumerate() {
                    self.ram[(base_phys + i) % RAM_SIZE] = b;
                }

                for rel in &res.relocations {
                    let p = phys_addr(load_seg.wrapping_add(rel.segment), rel.offset);
                    let cur = (self.ram[p] as u16) | ((self.ram[(p + 1) % RAM_SIZE] as u16) << 8);
                    let next = cur.wrapping_add(load_seg);
                    self.ram[p] = (next & 0xFF) as u8;
                    self.ram[(p + 1) % RAM_SIZE] = ((next >> 8) & 0xFF) as u8;
                }

                let psp_seg = load_seg.wrapping_sub(0x10);
                self.write_phys8(phys_addr(psp_seg, 0x0000), 0xCD);
                self.write_phys8(phys_addr(psp_seg, 0x0001), 0x20);
                self.regs.ds = psp_seg;
                self.regs.es = psp_seg;
                self.dta_segment = psp_seg;
                self.dta_offset = 0x0080;
            }
            OutputFormat::Bin | OutputFormat::Boot => {
                let base_phys = phys_addr(res.load_segment, res.load_offset);
                for (i, &b) in res.code_image.iter().enumerate() {
                    self.ram[(base_phys + i) % RAM_SIZE] = b;
                }
                if res.format == OutputFormat::Boot {
                    let copy_len = res.code_image.len().min(VirtualFloppy::SECTOR_SIZE);
                    self.floppy.data[..copy_len].copy_from_slice(&res.code_image[..copy_len]);
                }
                self.dta_segment = self.regs.ds;
                self.dta_offset = 0x0080;
            }
        }

        if let Some(binf) = &res.binf {
            for patch in &binf.mem_patches {
                for (i, &b) in patch.bytes.iter().enumerate() {
                    let addr = (patch.phys_addr as usize + i) % RAM_SIZE;
                    self.ram[addr] = b;
                }
            }
        }

        self.status = CpuStatus::Ready;
    }

    pub fn reload(&mut self) {
        if let Some(prog) = self.last_loaded_program.clone() {
            self.load_program(&prog);
        } else {
            self.reset();
        }
    }

    /// Writes MS-DOS PSP command tail at `PSP:0080h` (`[len, ' ', ...args, 0x0D]`).
    /// Note: `psp_seg` is `regs.cs` for `.COM` or `load_segment - 0x10` for `.EXE`.
    pub fn set_command_line_args(&mut self, args: &str) {
        let psp_seg = match self.last_loaded_program.as_ref().map(|p| p.format) {
            Some(OutputFormat::Exe) => self
                .last_loaded_program
                .as_ref()
                .map(|p| p.load_segment.wrapping_sub(0x10))
                .unwrap_or(self.regs.ds),
            _ => self.regs.cs,
        };
        let trimmed = args.trim();
        let mut tail: Vec<u8> = Vec::new();
        if !trimmed.is_empty() {
            tail.push(b' ');
            for &b in trimmed.as_bytes() {
                if tail.len() >= 126 {
                    break;
                }
                tail.push(b);
            }
        }
        let len = tail.len() as u8;
        self.write_phys8(phys_addr(psp_seg, 0x0080), len);
        for (i, &b) in tail.iter().enumerate() {
            self.write_phys8(phys_addr(psp_seg, 0x0081 + i as u16), b);
        }
        self.write_phys8(phys_addr(psp_seg, 0x0081 + len as u16), 0x0D);
    }

    /// Boots sector 1 (C=0, H=0, S=1) from `VirtualFloppy` to `0000:7C00` (IBM PC IPL).
    pub fn boot_from_floppy(&mut self) {
        let saved_floppy = self.floppy.data.clone();
        self.reset();
        self.floppy.data = saved_floppy;
        let sector0 = &self.floppy.data[..VirtualFloppy::SECTOR_SIZE];
        let base = phys_addr(0x0000, 0x7C00);
        self.ram[base..base + VirtualFloppy::SECTOR_SIZE].copy_from_slice(sector0);
        self.regs = RegisterState {
            ax: 0,
            bx: 0,
            cx: 0,
            dx: 0x0000, // DL = 00h (Floppy A:)
            sp: 0x7C00,
            bp: 0,
            si: 0,
            di: 0,
            cs: 0x0000,
            ds: 0x0000,
            es: 0x0000,
            ss: 0x0000,
            ip: 0x7C00,
            flags: flag_masks::BASE_8086 | flag_masks::IF,
        };
        self.prev_regs = self.regs;
        self.status = CpuStatus::Ready;
    }

    pub fn to_snapshot(&self) -> CpuSnapshot {
        CpuSnapshot {
            magic: "emu8086-state-v1".to_string(),
            regs: self.regs,
            prev_regs: self.prev_regs,
            ram_rle: rle_encode(&self.ram),
            floppy_rle: rle_encode(&self.floppy.data),
            vdrive: self.vdrive.clone_state(),
            status: self.status,
            error_message: self.error_message.clone(),
            exit_code: self.exit_code,
            step_count: self.step_count,
            breakpoints: self.breakpoints.iter().copied().collect(),
            watchpoints: self.watchpoints.iter().copied().collect(),
            stack_annotations: self
                .stack_annotations
                .iter()
                .map(|(&k, v)| (k, v.clone()))
                .collect(),
            stop_condition: self.stop_condition.clone(),
            dta_segment: self.dta_segment,
            dta_offset: self.dta_offset,
            dos_mem_blocks: self.dos_mem_blocks.clone(),
            screen: self.screen.clone(),
            mouse: self.mouse,
            fpu: self.fpu.clone(),
            last_alu_op: self.last_alu_op.clone(),
            last_loaded_program: self.last_loaded_program.clone(),
        }
    }

    pub fn from_snapshot(&mut self, snap: &CpuSnapshot) -> Result<(), String> {
        if snap.magic != "emu8086-state-v1" {
            return Err(format!("Unsupported state magic: {}", snap.magic));
        }
        let ram = rle_decode(&snap.ram_rle, RAM_SIZE).or_else(|e| {
            rle_decode(&snap.ram_rle, OLD_SNAPSHOT_RAM_SIZE)
                .map(|mut old| {
                    old.truncate(RAM_SIZE);
                    old
                })
                .map_err(|_| e)
        })?;
        let floppy = rle_decode(&snap.floppy_rle, VirtualFloppy::TOTAL_BYTES)?;
        self.ram = ram;
        self.floppy.data = floppy;
        self.vdrive.restore_state(&snap.vdrive);
        self.regs = snap.regs;
        self.prev_regs = snap.prev_regs;
        self.status = snap.status;
        self.error_message = snap.error_message.clone();
        self.exit_code = snap.exit_code;
        self.step_count = snap.step_count;
        self.breakpoints = snap.breakpoints.iter().copied().collect();
        self.watchpoints = snap.watchpoints.iter().copied().collect();
        self.stack_annotations = snap.stack_annotations.iter().cloned().collect();
        self.stop_condition = snap.stop_condition.clone();
        self.dta_segment = snap.dta_segment;
        self.dta_offset = snap.dta_offset;
        self.dos_mem_blocks = snap.dos_mem_blocks.clone();
        self.screen = snap.screen.clone();
        self.mouse = snap.mouse;
        self.fpu = snap.fpu.clone();
        self.last_alu_op = snap.last_alu_op.clone();
        self.last_loaded_program = snap.last_loaded_program.clone();
        self.undo_history.clear();
        self.active_undo = None;
        Ok(())
    }

    pub fn save_state_file(&self, path: &std::path::Path) -> Result<(), String> {
        let snap = self.to_snapshot();
        let json = serde_json::to_string(&snap).map_err(|e| format!("serialize state: {}", e))?;
        std::fs::write(path, json).map_err(|e| format!("write state: {}", e))
    }

    pub fn load_state_file(&mut self, path: &std::path::Path) -> Result<(), String> {
        let json = std::fs::read_to_string(path).map_err(|e| format!("read state: {}", e))?;
        let snap: CpuSnapshot =
            serde_json::from_str(&json).map_err(|e| format!("parse state: {}", e))?;
        self.from_snapshot(&snap)
    }

    pub fn can_step_back(&self) -> bool {
        !self.undo_history.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_history.len()
    }

    pub fn trigger_beep(&mut self) {
        self.beep_count += 1;
    }

    // --- Key & Mouse inputs ---

    pub fn push_key(&mut self, ascii: u8, scancode: u8) {
        self.push_key_event(KeyEvent8086 { ascii, scancode });
    }

    pub fn push_key_event(&mut self, ev: KeyEvent8086) {
        if self.key_queue.len() >= 32 {
            self.trigger_beep();
            return;
        }
        self.key_queue.push_back(ev);
        if self.status == CpuStatus::WaitingKey {
            self.status = CpuStatus::Paused;
        }
    }

    pub fn push_string(&mut self, text: &str) {
        for b in text.bytes() {
            let ascii = if b == b'\n' { 0x0D } else { b };
            self.push_key(ascii, 0);
        }
    }

    pub fn pop_key(&mut self) -> Option<KeyEvent8086> {
        self.key_queue.pop_front()
    }

    pub fn peek_key(&self) -> Option<KeyEvent8086> {
        self.key_queue.front().copied()
    }

    pub fn clear_keys(&mut self) {
        self.key_queue.clear();
    }

    pub fn set_mouse(&mut self, x: u16, y: u16, buttons: u8) {
        self.mouse.x = x;
        self.mouse.y = y;
        self.mouse.buttons = buttons & 0x07;
    }

    // --- Memory & Port helpers ---

    #[inline]
    pub fn read_phys8(&self, addr: usize) -> u8 {
        self.ram[addr % RAM_SIZE]
    }

    #[inline]
    pub fn read_phys16(&self, addr: usize) -> u16 {
        let a = addr % RAM_SIZE;
        let b = (addr + 1) % RAM_SIZE;
        (self.ram[a] as u16) | ((self.ram[b] as u16) << 8)
    }

    #[inline]
    pub fn write_phys8(&mut self, addr: usize, val: u8) {
        let a = addr % RAM_SIZE;
        if let Some(undo) = self.active_undo.as_mut() {
            undo.mem_delta.entry(a).or_insert(self.ram[a]);
        }
        if self.watchpoints.contains(&a) {
            self.last_watchpoint_hit = Some(a);
        }
        self.ram[a] = val;
    }

    #[inline]
    pub fn write_phys16(&mut self, addr: usize, val: u16) {
        self.write_phys8(addr, (val & 0xFF) as u8);
        self.write_phys8(addr + 1, ((val >> 8) & 0xFF) as u8);
    }

    #[inline]
    pub fn read_mem8(&self, seg: u16, off: u16) -> u8 {
        self.ram[phys_addr(seg, off)]
    }

    #[inline]
    pub fn read_mem16(&self, seg: u16, off: u16) -> u16 {
        let lo = self.ram[phys_addr(seg, off)] as u16;
        let hi = self.ram[phys_addr(seg, off.wrapping_add(1))] as u16;
        lo | (hi << 8)
    }

    #[inline]
    pub fn write_mem8(&mut self, seg: u16, off: u16, val: u8) {
        self.write_phys8(phys_addr(seg, off), val);
    }

    #[inline]
    pub fn write_mem16(&mut self, seg: u16, off: u16, val: u16) {
        self.write_mem8(seg, off, (val & 0xFF) as u8);
        self.write_mem8(seg, off.wrapping_add(1), ((val >> 8) & 0xFF) as u8);
    }

    #[inline]
    pub fn write_mem32(&mut self, seg: u16, off: u16, val: u32) {
        self.write_mem16(seg, off, (val & 0xFFFF) as u16);
        self.write_mem16(seg, off.wrapping_add(2), ((val >> 16) & 0xFFFF) as u16);
    }

    #[inline]
    pub fn read_byte(&self, seg: u16, off: u16) -> u8 {
        self.read_mem8(seg, off)
    }

    #[inline]
    pub fn read_word(&self, seg: u16, off: u16) -> u16 {
        self.read_mem16(seg, off)
    }

    #[inline]
    pub fn write_byte(&mut self, seg: u16, off: u16, val: u8) {
        self.write_mem8(seg, off, val);
    }

    #[inline]
    pub fn write_word(&mut self, seg: u16, off: u16, val: u16) {
        self.write_mem16(seg, off, val);
    }

    #[inline]
    fn record_step_port(&mut self, port: u16) {
        if !self.last_step_ports.contains(&port) {
            self.last_step_ports.push(port);
        }
    }

    pub fn read_port8(&mut self, port: u16) -> u8 {
        self.record_step_port(port);
        self.port_bus.read_byte(port)
    }

    pub fn read_port16(&mut self, port: u16) -> u16 {
        self.record_step_port(port);
        self.port_bus.read_word(port)
    }

    pub fn write_port8(&mut self, port: u16, val: u8) {
        self.record_step_port(port);
        if let Some(undo) = self.active_undo.as_mut() {
            undo.port_delta
                .entry(port)
                .or_insert(self.port_bus.ports[port as usize]);
        }
        self.port_bus.write_byte(port, val);
    }

    pub fn write_port16(&mut self, port: u16, val: u16) {
        self.record_step_port(port);
        let p_hi = port.wrapping_add(1);
        if let Some(undo) = self.active_undo.as_mut() {
            undo.port_delta
                .entry(port)
                .or_insert(self.port_bus.ports[port as usize]);
            undo.port_delta
                .entry(p_hi)
                .or_insert(self.port_bus.ports[p_hi as usize]);
        }
        self.port_bus.write_word(port, val);
    }

    // --- Register helpers ---

    #[inline]
    fn get_reg8(&self, idx: u8) -> u8 {
        match idx & 7 {
            0 => (self.regs.ax & 0xFF) as u8,
            1 => (self.regs.cx & 0xFF) as u8,
            2 => (self.regs.dx & 0xFF) as u8,
            3 => (self.regs.bx & 0xFF) as u8,
            4 => ((self.regs.ax >> 8) & 0xFF) as u8,
            5 => ((self.regs.cx >> 8) & 0xFF) as u8,
            6 => ((self.regs.dx >> 8) & 0xFF) as u8,
            7 => ((self.regs.bx >> 8) & 0xFF) as u8,
            _ => 0,
        }
    }

    #[inline]
    fn set_reg8(&mut self, idx: u8, val: u8) {
        let b = val as u16;
        match idx & 7 {
            0 => self.regs.ax = (self.regs.ax & 0xFF00) | b,
            1 => self.regs.cx = (self.regs.cx & 0xFF00) | b,
            2 => self.regs.dx = (self.regs.dx & 0xFF00) | b,
            3 => self.regs.bx = (self.regs.bx & 0xFF00) | b,
            4 => self.regs.ax = (self.regs.ax & 0x00FF) | (b << 8),
            5 => self.regs.cx = (self.regs.cx & 0x00FF) | (b << 8),
            6 => self.regs.dx = (self.regs.dx & 0x00FF) | (b << 8),
            7 => self.regs.bx = (self.regs.bx & 0x00FF) | (b << 8),
            _ => {}
        }
    }

    #[inline]
    fn get_reg16(&self, idx: u8) -> u16 {
        match idx & 7 {
            0 => self.regs.ax,
            1 => self.regs.cx,
            2 => self.regs.dx,
            3 => self.regs.bx,
            4 => self.regs.sp,
            5 => self.regs.bp,
            6 => self.regs.si,
            7 => self.regs.di,
            _ => 0,
        }
    }

    #[inline]
    fn set_reg16(&mut self, idx: u8, val: u16) {
        match idx & 7 {
            0 => self.regs.ax = val,
            1 => self.regs.cx = val,
            2 => self.regs.dx = val,
            3 => self.regs.bx = val,
            4 => self.regs.sp = val,
            5 => self.regs.bp = val,
            6 => self.regs.si = val,
            7 => self.regs.di = val,
            _ => {}
        }
    }

    #[inline]
    fn get_sreg(&self, idx: u8) -> u16 {
        match idx & 3 {
            0 => self.regs.es,
            1 => self.regs.cs,
            2 => self.regs.ss,
            3 => self.regs.ds,
            _ => 0,
        }
    }

    #[inline]
    fn set_sreg(&mut self, idx: u8, val: u16) {
        match idx & 3 {
            0 => self.regs.es = val,
            1 => self.regs.cs = val,
            2 => self.regs.ss = val,
            3 => self.regs.ds = val,
            _ => {}
        }
    }

    // --- Flag helpers ---

    #[inline]
    fn get_flag(&self, mask: u16) -> bool {
        (self.regs.flags & mask) != 0
    }

    #[inline]
    fn set_flag(&mut self, mask: u16, on: bool) {
        if on {
            self.regs.flags |= mask;
        } else {
            self.regs.flags &= !mask;
        }
    }

    #[inline]
    fn set_szp8(&mut self, r: u8) {
        self.set_flag(flag_masks::ZF, r == 0);
        self.set_flag(flag_masks::SF, (r & 0x80) != 0);
        self.set_flag(flag_masks::PF, PARITY_TABLE[r as usize] == 1);
    }

    #[inline]
    fn set_szp16(&mut self, r: u16) {
        self.set_flag(flag_masks::ZF, r == 0);
        self.set_flag(flag_masks::SF, (r & 0x8000) != 0);
        self.set_flag(flag_masks::PF, PARITY_TABLE[(r & 0xFF) as usize] == 1);
    }

    #[inline]
    fn push16(&mut self, val: u16) {
        self.regs.sp = self.regs.sp.wrapping_sub(2);
        let ss = self.regs.ss;
        let sp = self.regs.sp;
        self.write_mem16(ss, sp, val);
    }

    #[inline]
    fn pop16(&mut self) -> u16 {
        let val = self.read_mem16(self.regs.ss, self.regs.sp);
        self.regs.sp = self.regs.sp.wrapping_add(2);
        val
    }

    #[inline]
    fn fetch8(&mut self) -> u8 {
        let b = self.ram[phys_addr(self.regs.cs, self.regs.ip)];
        self.regs.ip = self.regs.ip.wrapping_add(1);
        b
    }

    #[inline]
    fn fetch16(&mut self) -> u16 {
        let lo = self.fetch8() as u16;
        let hi = self.fetch8() as u16;
        lo | (hi << 8)
    }

    // --- ALU operations ---

    fn record_alu_op(
        &mut self,
        mnemonic: &str,
        op_a_val: u16,
        op_b_val: u16,
        result_val: u16,
        is_word: bool,
        flags_before: u16,
        description: String,
    ) {
        self.last_alu_op = AluLastOp {
            mnemonic: mnemonic.to_string(),
            op_a_name: if is_word { "DST16".into() } else { "DST8".into() },
            op_a_val,
            op_b_name: if is_word { "SRC16".into() } else { "SRC8".into() },
            op_b_val,
            result_val,
            is_word,
            flags_before,
            flags_after: self.regs.flags,
            description,
        };
    }

    fn alu8(&mut self, op: u8, dst: u8, src: u8) -> u8 {
        let a = dst as i32;
        let b = src as i32;
        let flags_before = self.regs.flags;
        let (mnemonic, out, calc_res) = match op & 7 {
            0 | 2 => {
                // ADD / ADC
                let c = if (op & 7) == 2 && self.get_flag(flag_masks::CF) { 1 } else { 0 };
                let sum = a + b + c;
                let res = (sum & 0xFF) as u8;
                self.set_flag(flag_masks::CF, sum > 0xFF);
                self.set_flag(flag_masks::AF, ((dst ^ src ^ res) & 0x10) != 0);
                self.set_flag(flag_masks::OF, (((dst ^ res) & (src ^ res)) & 0x80) != 0);
                self.set_szp8(res);
                (if (op & 7) == 2 { "ADC" } else { "ADD" }, res, res)
            }
            1 => {
                // OR
                let res = dst | src;
                self.set_flag(flag_masks::CF, false);
                self.set_flag(flag_masks::OF, false);
                self.set_flag(flag_masks::AF, false);
                self.set_szp8(res);
                ("OR", res, res)
            }
            3 | 5 | 7 => {
                // SBB / SUB / CMP
                let c = if (op & 7) == 3 && self.get_flag(flag_masks::CF) { 1 } else { 0 };
                let diff = a - b - c;
                let res = (diff & 0xFF) as u8;
                self.set_flag(flag_masks::CF, diff < 0);
                self.set_flag(flag_masks::AF, ((dst ^ src ^ res) & 0x10) != 0);
                self.set_flag(flag_masks::OF, (((dst ^ src) & (dst ^ res)) & 0x80) != 0);
                self.set_szp8(res);
                let mn = match op & 7 { 3 => "SBB", 5 => "SUB", _ => "CMP" };
                (mn, if (op & 7) == 7 { dst } else { res }, res)
            }
            4 => {
                // AND
                let res = dst & src;
                self.set_flag(flag_masks::CF, false);
                self.set_flag(flag_masks::OF, false);
                self.set_flag(flag_masks::AF, false);
                self.set_szp8(res);
                ("AND", res, res)
            }
            6 => {
                // XOR
                let res = dst ^ src;
                self.set_flag(flag_masks::CF, false);
                self.set_flag(flag_masks::OF, false);
                self.set_flag(flag_masks::AF, false);
                self.set_szp8(res);
                ("XOR", res, res)
            }
            _ => ("NOP", dst, dst),
        };
        let desc = format!("{mnemonic} {:02X}h, {:02X}h => {:02X}h", dst, src, calc_res);
        self.record_alu_op(mnemonic, dst as u16, src as u16, calc_res as u16, false, flags_before, desc);
        out
    }

    fn alu16(&mut self, op: u8, dst: u16, src: u16) -> u16 {
        let a = dst as i32;
        let b = src as i32;
        let flags_before = self.regs.flags;
        let (mnemonic, out, calc_res) = match op & 7 {
            0 | 2 => {
                // ADD / ADC
                let c = if (op & 7) == 2 && self.get_flag(flag_masks::CF) { 1 } else { 0 };
                let sum = a + b + c;
                let res = (sum & 0xFFFF) as u16;
                self.set_flag(flag_masks::CF, sum > 0xFFFF);
                self.set_flag(flag_masks::AF, ((dst ^ src ^ res) & 0x10) != 0);
                self.set_flag(flag_masks::OF, (((dst ^ res) & (src ^ res)) & 0x8000) != 0);
                self.set_szp16(res);
                (if (op & 7) == 2 { "ADC" } else { "ADD" }, res, res)
            }
            1 => {
                // OR
                let res = dst | src;
                self.set_flag(flag_masks::CF, false);
                self.set_flag(flag_masks::OF, false);
                self.set_flag(flag_masks::AF, false);
                self.set_szp16(res);
                ("OR", res, res)
            }
            3 | 5 | 7 => {
                // SBB / SUB / CMP
                let c = if (op & 7) == 3 && self.get_flag(flag_masks::CF) { 1 } else { 0 };
                let diff = a - b - c;
                let res = (diff & 0xFFFF) as u16;
                self.set_flag(flag_masks::CF, diff < 0);
                self.set_flag(flag_masks::AF, ((dst ^ src ^ res) & 0x10) != 0);
                self.set_flag(flag_masks::OF, (((dst ^ src) & (dst ^ res)) & 0x8000) != 0);
                self.set_szp16(res);
                let mn = match op & 7 { 3 => "SBB", 5 => "SUB", _ => "CMP" };
                (mn, if (op & 7) == 7 { dst } else { res }, res)
            }
            4 => {
                // AND
                let res = dst & src;
                self.set_flag(flag_masks::CF, false);
                self.set_flag(flag_masks::OF, false);
                self.set_flag(flag_masks::AF, false);
                self.set_szp16(res);
                ("AND", res, res)
            }
            6 => {
                // XOR
                let res = dst ^ src;
                self.set_flag(flag_masks::CF, false);
                self.set_flag(flag_masks::OF, false);
                self.set_flag(flag_masks::AF, false);
                self.set_szp16(res);
                ("XOR", res, res)
            }
            _ => ("NOP", dst, dst),
        };
        let desc = format!("{mnemonic} {:04X}h, {:04X}h => {:04X}h", dst, src, calc_res);
        self.record_alu_op(mnemonic, dst, src, calc_res, true, flags_before, desc);
        out
    }

    fn inc8(&mut self, a: u8) -> u8 {
        let flags_before = self.regs.flags;
        let res = a.wrapping_add(1);
        self.set_flag(flag_masks::AF, ((a ^ 1 ^ res) & 0x10) != 0);
        self.set_flag(flag_masks::OF, a == 0x7F);
        self.set_szp8(res);
        self.record_alu_op("INC", a as u16, 1, res as u16, false, flags_before, format!("INC {:02X}h => {:02X}h", a, res));
        res
    }

    fn dec8(&mut self, a: u8) -> u8 {
        let flags_before = self.regs.flags;
        let res = a.wrapping_sub(1);
        self.set_flag(flag_masks::AF, ((a ^ 1 ^ res) & 0x10) != 0);
        self.set_flag(flag_masks::OF, a == 0x80);
        self.set_szp8(res);
        self.record_alu_op("DEC", a as u16, 1, res as u16, false, flags_before, format!("DEC {:02X}h => {:02X}h", a, res));
        res
    }

    fn inc16(&mut self, a: u16) -> u16 {
        let flags_before = self.regs.flags;
        let res = a.wrapping_add(1);
        self.set_flag(flag_masks::AF, ((a ^ 1 ^ res) & 0x10) != 0);
        self.set_flag(flag_masks::OF, a == 0x7FFF);
        self.set_szp16(res);
        self.record_alu_op("INC", a, 1, res, true, flags_before, format!("INC {:04X}h => {:04X}h", a, res));
        res
    }

    fn dec16(&mut self, a: u16) -> u16 {
        let flags_before = self.regs.flags;
        let res = a.wrapping_sub(1);
        self.set_flag(flag_masks::AF, ((a ^ 1 ^ res) & 0x10) != 0);
        self.set_flag(flag_masks::OF, a == 0x8000);
        self.set_szp16(res);
        self.record_alu_op("DEC", a, 1, res, true, flags_before, format!("DEC {:04X}h => {:04X}h", a, res));
        res
    }

    fn shift8(&mut self, op: u8, val: u8, count: u8) -> u8 {
        let mut v = val;
        if count == 0 {
            return v;
        }
        let mut cf = self.get_flag(flag_masks::CF);
        let mut of = self.get_flag(flag_masks::OF);

        for _ in 0..count {
            match op & 7 {
                0 => {
                    // ROL
                    let msb = (v >> 7) & 1;
                    v = (v << 1) | msb;
                    cf = msb == 1;
                    of = ((v >> 7) & 1) != (cf as u8);
                }
                1 => {
                    // ROR
                    let lsb = v & 1;
                    v = (v >> 1) | (lsb << 7);
                    cf = lsb == 1;
                    of = (((v >> 7) ^ (v >> 6)) & 1) == 1;
                }
                2 => {
                    // RCL
                    let msb = (v >> 7) & 1;
                    v = (v << 1) | (cf as u8);
                    cf = msb == 1;
                    of = ((v >> 7) & 1) != (cf as u8);
                }
                3 => {
                    // RCR
                    let lsb = v & 1;
                    let old_msb = (v >> 7) & 1;
                    of = old_msb != (cf as u8);
                    v = (v >> 1) | ((cf as u8) << 7);
                    cf = lsb == 1;
                }
                4 | 6 => {
                    // SHL / SAL
                    let msb = (v >> 7) & 1;
                    v <<= 1;
                    cf = msb == 1;
                    of = ((v >> 7) & 1) != (cf as u8);
                }
                5 => {
                    // SHR
                    let lsb = v & 1;
                    of = (v & 0x80) != 0;
                    v >>= 1;
                    cf = lsb == 1;
                }
                7 => {
                    // SAR
                    let lsb = v & 1;
                    v = (v >> 1) | (v & 0x80);
                    cf = lsb == 1;
                    of = false;
                }
                _ => {}
            }
        }

        self.set_flag(flag_masks::CF, cf);
        self.set_flag(flag_masks::OF, of);
        if (op & 7) >= 4 {
            self.set_szp8(v);
        }
        v
    }

    fn shift16(&mut self, op: u8, val: u16, count: u8) -> u16 {
        let mut v = val;
        if count == 0 {
            return v;
        }
        let mut cf = self.get_flag(flag_masks::CF);
        let mut of = self.get_flag(flag_masks::OF);

        for _ in 0..count {
            match op & 7 {
                0 => {
                    // ROL
                    let msb = (v >> 15) & 1;
                    v = (v << 1) | msb;
                    cf = msb == 1;
                    of = ((v >> 15) & 1) != (cf as u16);
                }
                1 => {
                    // ROR
                    let lsb = v & 1;
                    v = (v >> 1) | (lsb << 15);
                    cf = lsb == 1;
                    of = (((v >> 15) ^ (v >> 14)) & 1) == 1;
                }
                2 => {
                    // RCL
                    let msb = (v >> 15) & 1;
                    v = (v << 1) | (cf as u16);
                    cf = msb == 1;
                    of = ((v >> 15) & 1) != (cf as u16);
                }
                3 => {
                    // RCR
                    let lsb = v & 1;
                    let old_msb = (v >> 15) & 1;
                    of = old_msb != (cf as u16);
                    v = (v >> 1) | ((cf as u16) << 15);
                    cf = lsb == 1;
                }
                4 | 6 => {
                    // SHL / SAL
                    let msb = (v >> 15) & 1;
                    v <<= 1;
                    cf = msb == 1;
                    of = ((v >> 15) & 1) != (cf as u16);
                }
                5 => {
                    // SHR
                    let lsb = v & 1;
                    of = (v & 0x8000) != 0;
                    v >>= 1;
                    cf = lsb == 1;
                }
                7 => {
                    // SAR
                    let lsb = v & 1;
                    v = (v >> 1) | (v & 0x8000);
                    cf = lsb == 1;
                    of = false;
                }
                _ => {}
            }
        }

        self.set_flag(flag_masks::CF, cf);
        self.set_flag(flag_masks::OF, of);
        if (op & 7) >= 4 {
            self.set_szp16(v);
        }
        v
    }

    // --- ModR/M decoding & effective address ---

    fn decode_modrm_addr(&mut self, seg_override: Option<u16>) -> ModRmAddr {
        let modrm = self.fetch8();
        let mod_bits = (modrm >> 6) & 3;
        let reg = (modrm >> 3) & 7;
        let rm = modrm & 7;

        if mod_bits == 3 {
            return ModRmAddr {
                mod_bits,
                reg,
                rm,
                seg: 0,
                off: 0,
            };
        }

        let mut default_seg = self.regs.ds;
        let mut off: u16;

        if mod_bits == 0 && rm == 6 {
            off = self.fetch16();
        } else {
            off = match rm {
                0 => self.regs.bx.wrapping_add(self.regs.si),
                1 => self.regs.bx.wrapping_add(self.regs.di),
                2 => {
                    default_seg = self.regs.ss;
                    self.regs.bp.wrapping_add(self.regs.si)
                }
                3 => {
                    default_seg = self.regs.ss;
                    self.regs.bp.wrapping_add(self.regs.di)
                }
                4 => self.regs.si,
                5 => self.regs.di,
                6 => {
                    default_seg = self.regs.ss;
                    self.regs.bp
                }
                _ => self.regs.bx,
            };
            if mod_bits == 1 {
                let disp = self.fetch8() as i8 as i16 as u16;
                off = off.wrapping_add(disp);
            } else if mod_bits == 2 {
                let disp = self.fetch16();
                off = off.wrapping_add(disp);
            }
        }

        ModRmAddr {
            mod_bits,
            reg,
            rm,
            seg: seg_override.unwrap_or(default_seg),
            off,
        }
    }

    #[inline]
    fn read_rm8(&self, m: ModRmAddr) -> u8 {
        if m.mod_bits == 3 {
            self.get_reg8(m.rm)
        } else {
            self.read_mem8(m.seg, m.off)
        }
    }

    #[inline]
    fn write_rm8(&mut self, m: ModRmAddr, val: u8) {
        if m.mod_bits == 3 {
            self.set_reg8(m.rm, val);
        } else {
            self.write_mem8(m.seg, m.off, val);
        }
    }

    #[inline]
    fn read_rm16(&self, m: ModRmAddr) -> u16 {
        if m.mod_bits == 3 {
            self.get_reg16(m.rm)
        } else {
            self.read_mem16(m.seg, m.off)
        }
    }

    #[inline]
    fn write_rm16(&mut self, m: ModRmAddr, val: u16) {
        if m.mod_bits == 3 {
            self.set_reg16(m.rm, val);
        } else {
            self.write_mem16(m.seg, m.off, val);
        }
    }

    fn eval_jcc(&self, cc: u8) -> bool {
        let cf = self.get_flag(flag_masks::CF);
        let pf = self.get_flag(flag_masks::PF);
        let zf = self.get_flag(flag_masks::ZF);
        let sf = self.get_flag(flag_masks::SF);
        let of = self.get_flag(flag_masks::OF);
        match cc & 0x0F {
            0x0 => of,
            0x1 => !of,
            0x2 => cf,
            0x3 => !cf,
            0x4 => zf,
            0x5 => !zf,
            0x6 => cf || zf,
            0x7 => !cf && !zf,
            0x8 => sf,
            0x9 => !sf,
            0xA => pf,
            0xB => !pf,
            0xC => sf != of,
            0xD => sf == of,
            0xE => zf || (sf != of),
            0xF => !zf && (sf == of),
            _ => false,
        }
    }

    // --- Interrupts ---

    fn invoke_interrupt(&mut self, int_num: u8, retry_ip: u16) -> InterruptOutcome {
        let base = (int_num as usize) * 4;
        let vec_off = self.read_phys16(base);
        let vec_seg = self.read_phys16(base + 2);
        let stub_phys = phys_addr(vec_seg, vec_off);

        // Check if IVT points to an emu8086 BIOS hypercall stub: FF FF CD <int> CF
        if stub_phys + 4 < self.ram.len()
            && self.ram[stub_phys] == 0xFF
            && self.ram[stub_phys + 1] == 0xFF
            && self.ram[stub_phys + 2] == 0xCD
            && self.ram[stub_phys + 4] == 0xCF
        {
            let stub_int = self.ram[stub_phys + 3];
            if stub_int == 0x21 {
                if let Some(undo) = self.active_undo.as_mut() {
                    if undo.vdrive_snapshot.is_none() {
                        undo.vdrive_snapshot = Some(self.vdrive.clone_state());
                    }
                }
            }
            let res = dispatch_bios_dos_interrupt(self, stub_int);
            if res == InterruptOutcome::WaitingKey {
                self.regs.ip = retry_ip;
                return InterruptOutcome::WaitingKey;
            }
            return res;
        }

        // Real IVT vector dispatch into RAM/custom ISR
        let flags = self.regs.flags;
        let cs = self.regs.cs;
        let ip = self.regs.ip;
        self.push16(flags);
        self.push16(cs);
        self.push16(ip);
        self.set_flag(flag_masks::IF, false);
        self.set_flag(flag_masks::TF, false);
        self.regs.cs = vec_seg;
        self.regs.ip = vec_off;
        InterruptOutcome::Continue
    }

    fn poll_hardware_interrupts(&mut self) {
        if !self.get_flag(flag_masks::IF) {
            return;
        }
        let mut pending: Option<usize> = None;
        for vec in 0..256usize {
            if self.port_bus.hw_interrupts[vec] != 0 {
                self.port_bus.hw_interrupts[vec] = 0;
                pending = Some(vec);
                break;
            }
        }
        if let Some(vec) = pending {
            let vec_off = self.read_phys16(vec * 4);
            let vec_seg = self.read_phys16(vec * 4 + 2);
            let flags = self.regs.flags;
            let cs = self.regs.cs;
            let ip = self.regs.ip;
            self.push16(flags);
            self.push16(cs);
            self.push16(ip);
            self.set_flag(flag_masks::IF, false);
            self.set_flag(flag_masks::TF, false);
            self.regs.cs = vec_seg;
            self.regs.ip = vec_off;
        }
    }

    // --- Execution ---

    pub fn step(&mut self) -> StepResult {
        self.last_step_ports.clear();
        self.last_watchpoint_hit = None;
        if matches!(self.status, CpuStatus::Halted | CpuStatus::Error) {
            return StepResult {
                executed: None,
                status: self.status,
                changed_regs: Vec::new(),
                error: self.error_message.clone(),
                stop_condition_matched: None,
                watchpoint_hit: None,
            };
        }

        self.poll_hardware_interrupts();

        let start_regs = self.regs;
        self.prev_regs = self.regs;

        let undo_frame = UndoFrame {
            regs: self.regs,
            status: self.status,
            error_message: self.error_message.clone(),
            exit_code: self.exit_code,
            step_count: self.step_count,
            dta_segment: self.dta_segment,
            dta_offset: self.dta_offset,
            screen: self.screen.clone(),
            mouse: self.mouse,
            fpu: self.fpu.clone(),
            key_queue: self.key_queue.clone(),
            dos_line_buffer: self.dos_line_buffer.clone(),
            mem_delta: HashMap::new(),
            port_delta: HashMap::new(),
            vdrive_snapshot: None,
        };

        let start_cs = self.regs.cs;
        let start_ip = self.regs.ip;
        let decoded = disassemble_one(&self.ram, start_cs, start_ip);

        self.active_undo = Some(undo_frame);
        self.status = CpuStatus::Running;

        let outcome = match self.execute_one(start_ip) {
            Ok(o) => o,
            Err(err_msg) => {
                self.error_message = Some(err_msg.clone());
                self.status = CpuStatus::Error;
                self.active_undo = None;
                return StepResult {
                    executed: Some(decoded),
                    status: CpuStatus::Error,
                    changed_regs: self.diff_regs(&start_regs),
                    error: Some(err_msg),
                    stop_condition_matched: None,
                    watchpoint_hit: self.last_watchpoint_hit.take(),
                };
            }
        };

        let finished_undo = self.active_undo.take();

        if outcome == InterruptOutcome::WaitingKey {
            self.status = CpuStatus::WaitingKey;
            return StepResult {
                executed: Some(decoded),
                status: CpuStatus::WaitingKey,
                changed_regs: self.diff_regs(&start_regs),
                error: None,
                stop_condition_matched: None,
                watchpoint_hit: self.last_watchpoint_hit.take(),
            };
        }

        if outcome == InterruptOutcome::Error {
            self.status = CpuStatus::Error;
            return StepResult {
                executed: Some(decoded),
                status: CpuStatus::Error,
                changed_regs: self.diff_regs(&start_regs),
                error: self.error_message.clone(),
                stop_condition_matched: None,
                watchpoint_hit: self.last_watchpoint_hit.take(),
            };
        }

        // Update stack frame visualizer metadata
        let sp_after = self.regs.sp;
        let sp_before = start_regs.sp;
        if sp_after < sp_before {
            let ret_ip = start_ip.wrapping_add(decoded.length as u16);
            if decoded.is_call {
                self.stack_annotations.insert(
                    sp_after,
                    StackAnnotation {
                        sp: sp_after,
                        tag: StackTag::CallReturn,
                        label: format!("ret {:04X}:{:04X}", start_cs, ret_ip),
                    },
                );
            } else if decoded.is_int {
                self.stack_annotations.insert(
                    sp_after,
                    StackAnnotation {
                        sp: sp_after,
                        tag: StackTag::IntReturn,
                        label: format!("iret {:04X}:{:04X}", start_cs, ret_ip),
                    },
                );
            } else if decoded.mnemonic.to_ascii_lowercase().starts_with("push") {
                self.stack_annotations.insert(
                    sp_after,
                    StackAnnotation {
                        sp: sp_after,
                        tag: StackTag::Push,
                        label: decoded.text.clone(),
                    },
                );
            }
        } else if sp_after > sp_before {
            self.stack_annotations
                .retain(|&sp_key, _| sp_key < sp_before || sp_key >= sp_after);
        }

        self.step_count += 1;
        if let Some(frame) = finished_undo {
            self.undo_history.push_back(frame);
            if self.undo_history.len() > MAX_UNDO_FRAMES {
                self.undo_history.pop_front();
            }
        }

        if outcome == InterruptOutcome::Halt {
            self.status = if self.error_message.is_some() {
                CpuStatus::Error
            } else {
                CpuStatus::Halted
            };
        } else {
            self.status = CpuStatus::Paused;
        }

        StepResult {
            executed: Some(decoded),
            status: self.status,
            changed_regs: self.diff_regs(&start_regs),
            error: self.error_message.clone(),
            stop_condition_matched: None,
            watchpoint_hit: self.last_watchpoint_hit.take(),
        }
    }

    pub fn step_over(&mut self) -> StepResult {
        if matches!(self.status, CpuStatus::Halted | CpuStatus::Error) {
            return StepResult {
                executed: None,
                status: self.status,
                changed_regs: Vec::new(),
                error: self.error_message.clone(),
                stop_condition_matched: None,
                watchpoint_hit: None,
            };
        }
        let start_regs = self.regs;
        let first = disassemble_one(&self.ram, self.regs.cs, self.regs.ip);
        let mnem = first.mnemonic.to_ascii_lowercase();
        let text_lc = first.text.to_ascii_lowercase();
        let is_rep = mnem.starts_with("rep")
            || text_lc.starts_with("rep ")
            || text_lc.starts_with("repe ")
            || text_lc.starts_with("repz ")
            || text_lc.starts_with("repne ")
            || text_lc.starts_with("repnz ");
        let should_step_over =
            first.is_call || first.is_int || mnem.starts_with("loop") || is_rep;

        if !should_step_over {
            return self.step();
        }

        let ret_seg = self.regs.cs;
        let ret_off = self.regs.ip.wrapping_add(first.length as u16);

        let mut ports_seen: Vec<u16> = Vec::new();
        let mut last = self.step();
        ports_seen.extend(self.last_step_ports.iter().copied());
        let mut guard = 0usize;
        while matches!(last.status, CpuStatus::Paused | CpuStatus::Running)
            && (self.regs.cs != ret_seg || self.regs.ip != ret_off)
            && last.watchpoint_hit.is_none()
            && !self.breakpoints.contains(&phys_addr(self.regs.cs, self.regs.ip))
            && guard < 500_000
        {
            last = self.step();
            ports_seen.extend(self.last_step_ports.iter().copied());
            guard += 1;
        }
        ports_seen.sort_unstable();
        ports_seen.dedup();
        self.last_step_ports = ports_seen;

        StepResult {
            executed: Some(first),
            status: last.status,
            changed_regs: self.diff_regs(&start_regs),
            error: last.error,
            stop_condition_matched: None,
            watchpoint_hit: last.watchpoint_hit,
        }
    }

    pub fn step_back(&mut self) -> bool {
        let Some(frame) = self.undo_history.pop_back() else {
            return false;
        };

        for (addr, prev_byte) in frame.mem_delta {
            self.ram[addr] = prev_byte;
        }
        for (port, prev_val) in frame.port_delta {
            self.port_bus.ports[port as usize] = prev_val;
        }
        if let Some(snap) = frame.vdrive_snapshot {
            self.vdrive.restore_state(&snap);
        }

        self.regs = frame.regs;
        self.prev_regs = frame.regs;
        self.status = if frame.status == CpuStatus::Running {
            CpuStatus::Paused
        } else {
            frame.status
        };
        self.error_message = frame.error_message;
        self.exit_code = frame.exit_code;
        self.step_count = frame.step_count;
        self.dta_segment = frame.dta_segment;
        self.dta_offset = frame.dta_offset;
        self.screen = frame.screen;
        self.mouse = frame.mouse;
        self.fpu = frame.fpu;
        self.key_queue = frame.key_queue;
        self.dos_line_buffer = frame.dos_line_buffer;
        true
    }

    pub fn run_batch(&mut self, max_steps: usize) -> StepResult {
        self.run_batch_with_condition(max_steps, None)
    }

    pub fn run_batch_with_condition(
        &mut self,
        max_steps: usize,
        stop_condition: Option<&str>,
    ) -> StepResult {
        let start_regs = self.regs;
        let owned_cond: Option<String> = match stop_condition {
            Some(c) => Some(c.to_string()),
            None if self.stop_condition.enabled => Some(self.stop_condition.expression.clone()),
            None => None,
        };

        let mut last = StepResult {
            executed: None,
            status: self.status,
            changed_regs: Vec::new(),
            error: self.error_message.clone(),
            stop_condition_matched: None,
            watchpoint_hit: None,
        };

        for _ in 0..max_steps {
            if matches!(
                self.status,
                CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey
            ) {
                break;
            }
            last = self.step();
            if matches!(
                last.status,
                CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey
            ) {
                break;
            }
            if last.watchpoint_hit.is_some() {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
            if self.breakpoints.contains(&phys_addr(self.regs.cs, self.regs.ip)) {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
            if let Some(cond) = owned_cond.as_deref() {
                if !cond.trim().is_empty() {
                    if let Ok(true) = self.evaluate_condition(cond) {
                        last.stop_condition_matched = Some(cond.to_string());
                        self.status = CpuStatus::Paused;
                        last.status = CpuStatus::Paused;
                        break;
                    }
                }
            }
        }

        StepResult {
            executed: last.executed,
            status: self.status,
            changed_regs: self.diff_regs(&start_regs),
            error: last.error,
            stop_condition_matched: last.stop_condition_matched,
            watchpoint_hit: last.watchpoint_hit,
        }
    }

    pub fn run_to_phys(&mut self, target_phys: usize, max_steps: usize) -> StepResult {
        let start_regs = self.regs;
        let mut last = StepResult {
            executed: None,
            status: self.status,
            changed_regs: Vec::new(),
            error: self.error_message.clone(),
            stop_condition_matched: None,
            watchpoint_hit: None,
        };

        for _ in 0..max_steps {
            if phys_addr(self.regs.cs, self.regs.ip) == target_phys {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
            if matches!(
                self.status,
                CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey
            ) {
                break;
            }
            last = self.step();
            if matches!(
                last.status,
                CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey
            ) {
                break;
            }
            if last.watchpoint_hit.is_some() {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
            if phys_addr(self.regs.cs, self.regs.ip) == target_phys
                || self.breakpoints.contains(&phys_addr(self.regs.cs, self.regs.ip))
            {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
        }

        StepResult {
            executed: last.executed,
            status: self.status,
            changed_regs: self.diff_regs(&start_regs),
            error: last.error,
            stop_condition_matched: last.stop_condition_matched,
            watchpoint_hit: last.watchpoint_hit,
        }
    }

    pub fn run_to_next_int(&mut self, max_steps: usize) -> StepResult {
        let start_regs = self.regs;
        let mut last = StepResult {
            executed: None,
            status: self.status,
            changed_regs: Vec::new(),
            error: self.error_message.clone(),
            stop_condition_matched: None,
            watchpoint_hit: None,
        };

        let mut ports_seen: Vec<u16> = Vec::new();
        for _ in 0..max_steps {
            let next = disassemble_one(&self.ram, self.regs.cs, self.regs.ip);
            if next.is_int {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
            if matches!(
                self.status,
                CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey
            ) {
                break;
            }
            last = self.step();
            ports_seen.extend(self.last_step_ports.iter().copied());
            if matches!(
                last.status,
                CpuStatus::Halted | CpuStatus::Error | CpuStatus::WaitingKey
            ) {
                break;
            }
            if last.watchpoint_hit.is_some() {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
            if self.breakpoints.contains(&phys_addr(self.regs.cs, self.regs.ip)) {
                self.status = CpuStatus::Paused;
                last.status = CpuStatus::Paused;
                break;
            }
        }
        ports_seen.sort_unstable();
        ports_seen.dedup();
        self.last_step_ports = ports_seen;

        StepResult {
            executed: last.executed,
            status: self.status,
            changed_regs: self.diff_regs(&start_regs),
            error: last.error,
            stop_condition_matched: last.stop_condition_matched,
            watchpoint_hit: last.watchpoint_hit,
        }
    }

    pub fn preview_effective_address(&self) -> Option<EffectiveAddrPreview> {
        let decoded = disassemble_one(&self.ram, self.regs.cs, self.regs.ip);
        let ops = decoded.operands.as_str();
        let open = ops.find('[')?;
        let close_rel = ops[open + 1..].find(']')?;
        let inner = ops[open + 1..open + 1 + close_rel].trim();
        if inner.is_empty() {
            return None;
        }

        // Check for segment override prefix immediately before '[' (e.g. "es:[bx+si]")
        let before = ops[..open].trim().to_ascii_lowercase();
        let seg_override = if before.ends_with("es:") {
            Some(self.regs.es)
        } else if before.ends_with("cs:") {
            Some(self.regs.cs)
        } else if before.ends_with("ss:") {
            Some(self.regs.ss)
        } else if before.ends_with("ds:") {
            Some(self.regs.ds)
        } else {
            None
        };

        let expr_clean = inner.replace(' ', "").to_ascii_lowercase();
        let mut off: i32 = 0;
        let mut uses_bp = false;

        // Parse +/- separated tokens
        let mut idx = 0usize;
        let bytes = expr_clean.as_bytes();
        while idx < bytes.len() {
            let mut sign = 1i32;
            if bytes[idx] == b'+' {
                idx += 1;
            } else if bytes[idx] == b'-' {
                sign = -1;
                idx += 1;
            }
            let start = idx;
            while idx < bytes.len() && bytes[idx] != b'+' && bytes[idx] != b'-' {
                idx += 1;
            }
            let tok = &expr_clean[start..idx];
            if tok.is_empty() {
                continue;
            }
            let val: i32 = match tok {
                "bx" => self.regs.bx as i32,
                "bp" => {
                    uses_bp = true;
                    self.regs.bp as i32
                }
                "si" => self.regs.si as i32,
                "di" => self.regs.di as i32,
                _ => {
                    if let Some(hex) = tok.strip_prefix("0x") {
                        i32::from_str_radix(hex, 16).ok()?
                    } else if let Some(hex) = tok.strip_suffix('h') {
                        i32::from_str_radix(hex, 16).ok()?
                    } else {
                        tok.parse::<i32>().ok()?
                    }
                }
            };
            off = off.wrapping_add(sign * val);
        }

        let off16 = (off as i16) as u16;
        let seg = seg_override.unwrap_or(if uses_bp { self.regs.ss } else { self.regs.ds });
        let phys = phys_addr(seg, off16);
        let byte_val = self.ram[phys];
        let word_val = self.read_mem16(seg, off16);

        Some(EffectiveAddrPreview {
            seg,
            off: off16,
            phys,
            byte_val,
            word_val,
            expr: format!("[{}]", inner),
        })
    }

    fn diff_regs(&self, prev: &RegisterState) -> Vec<String> {
        let mut changed = Vec::new();
        if self.regs.ax != prev.ax { changed.push("ax".into()); }
        if self.regs.bx != prev.bx { changed.push("bx".into()); }
        if self.regs.cx != prev.cx { changed.push("cx".into()); }
        if self.regs.dx != prev.dx { changed.push("dx".into()); }
        if self.regs.sp != prev.sp { changed.push("sp".into()); }
        if self.regs.bp != prev.bp { changed.push("bp".into()); }
        if self.regs.si != prev.si { changed.push("si".into()); }
        if self.regs.di != prev.di { changed.push("di".into()); }
        if self.regs.cs != prev.cs { changed.push("cs".into()); }
        if self.regs.ds != prev.ds { changed.push("ds".into()); }
        if self.regs.es != prev.es { changed.push("es".into()); }
        if self.regs.ss != prev.ss { changed.push("ss".into()); }
        if self.regs.ip != prev.ip { changed.push("ip".into()); }
        if self.regs.flags != prev.flags { changed.push("flags".into()); }
        changed
    }

    fn execute_one(&mut self, start_ip: u16) -> Result<InterruptOutcome, String> {
        // Recognize emu8086 BIOS hypercall FF FF CD <int>
        if self.ram[phys_addr(self.regs.cs, self.regs.ip)] == 0xFF
            && self.ram[phys_addr(self.regs.cs, self.regs.ip.wrapping_add(1))] == 0xFF
            && self.ram[phys_addr(self.regs.cs, self.regs.ip.wrapping_add(2))] == 0xCD
        {
            self.fetch8();
            self.fetch8();
            self.fetch8();
            let int_num = self.fetch8();
            if int_num == 0x21 {
                if let Some(undo) = self.active_undo.as_mut() {
                    if undo.vdrive_snapshot.is_none() {
                        undo.vdrive_snapshot = Some(self.vdrive.clone_state());
                    }
                }
            }
            let res = dispatch_bios_dos_interrupt(self, int_num);
            if res == InterruptOutcome::WaitingKey {
                self.regs.ip = start_ip;
                return Ok(InterruptOutcome::WaitingKey);
            }
            return Ok(res);
        }

        // Parse prefixes
        let mut seg_override: Option<u16> = None;
        let mut rep_prefix: Option<u8> = None; // 0xF3 = rep/repe, 0xF2 = repne

        for _ in 0..6 {
            let b = self.ram[phys_addr(self.regs.cs, self.regs.ip)];
            match b {
                0x26 => { seg_override = Some(self.regs.es); self.fetch8(); }
                0x2E => { seg_override = Some(self.regs.cs); self.fetch8(); }
                0x36 => { seg_override = Some(self.regs.ss); self.fetch8(); }
                0x3E => { seg_override = Some(self.regs.ds); self.fetch8(); }
                0xF0 => { self.fetch8(); } // LOCK
                0xF2 => { rep_prefix = Some(0xF2); self.fetch8(); }
                0xF3 => { rep_prefix = Some(0xF3); self.fetch8(); }
                _ => break,
            }
        }

        let op = self.fetch8();

        // Standard ALU 00..3F
        if (op & 0xC0) == 0x00 && (op & 7) < 6 {
            let alu_op = (op >> 3) & 7;
            let mode = op & 7;
            match mode {
                0 => {
                    let m = self.decode_modrm_addr(seg_override);
                    let lhs = self.read_rm8(m);
                    let rhs = self.get_reg8(m.reg);
                    let res = self.alu8(alu_op, lhs, rhs);
                    if alu_op != 7 {
                        self.write_rm8(m, res);
                    }
                }
                1 => {
                    let m = self.decode_modrm_addr(seg_override);
                    let lhs = self.read_rm16(m);
                    let rhs = self.get_reg16(m.reg);
                    let res = self.alu16(alu_op, lhs, rhs);
                    if alu_op != 7 {
                        self.write_rm16(m, res);
                    }
                }
                2 => {
                    let m = self.decode_modrm_addr(seg_override);
                    let lhs = self.get_reg8(m.reg);
                    let rhs = self.read_rm8(m);
                    let res = self.alu8(alu_op, lhs, rhs);
                    if alu_op != 7 {
                        self.set_reg8(m.reg, res);
                    }
                }
                3 => {
                    let m = self.decode_modrm_addr(seg_override);
                    let lhs = self.get_reg16(m.reg);
                    let rhs = self.read_rm16(m);
                    let res = self.alu16(alu_op, lhs, rhs);
                    if alu_op != 7 {
                        self.set_reg16(m.reg, res);
                    }
                }
                4 => {
                    let imm = self.fetch8();
                    let res = self.alu8(alu_op, (self.regs.ax & 0xFF) as u8, imm);
                    if alu_op != 7 {
                        self.set_reg8(0, res);
                    }
                }
                _ => {
                    let imm = self.fetch16();
                    let res = self.alu16(alu_op, self.regs.ax, imm);
                    if alu_op != 7 {
                        self.regs.ax = res;
                    }
                }
            }
            return Ok(InterruptOutcome::Continue);
        }

        // INC / DEC / PUSH / POP r16
        if (0x40..=0x47).contains(&op) {
            let idx = op & 7;
            let v = self.get_reg16(idx);
            let r = self.inc16(v);
            self.set_reg16(idx, r);
            return Ok(InterruptOutcome::Continue);
        }
        if (0x48..=0x4F).contains(&op) {
            let idx = op & 7;
            let v = self.get_reg16(idx);
            let r = self.dec16(v);
            self.set_reg16(idx, r);
            return Ok(InterruptOutcome::Continue);
        }
        if (0x50..=0x57).contains(&op) {
            let idx = op & 7;
            if idx == 4 {
                // 8086 PUSH SP pushes decremented SP
                self.regs.sp = self.regs.sp.wrapping_sub(2);
                let ss = self.regs.ss;
                let sp = self.regs.sp;
                self.write_mem16(ss, sp, sp);
            } else {
                let v = self.get_reg16(idx);
                self.push16(v);
            }
            return Ok(InterruptOutcome::Continue);
        }
        if (0x58..=0x5F).contains(&op) {
            let val = self.pop16();
            self.set_reg16(op & 7, val);
            return Ok(InterruptOutcome::Continue);
        }

        // Jcc 70..7F
        if (0x70..=0x7F).contains(&op) {
            let disp = self.fetch8() as i8 as i16 as u16;
            if self.eval_jcc(op & 0x0F) {
                self.regs.ip = self.regs.ip.wrapping_add(disp);
            }
            return Ok(InterruptOutcome::Continue);
        }

        // XCHG AX, r16 (91..97)
        if (0x91..=0x97).contains(&op) {
            let idx = op & 7;
            let tmp = self.regs.ax;
            self.regs.ax = self.get_reg16(idx);
            self.set_reg16(idx, tmp);
            return Ok(InterruptOutcome::Continue);
        }

        // MOV r8, imm8 (B0..B7)
        if (0xB0..=0xB7).contains(&op) {
            let imm = self.fetch8();
            self.set_reg8(op & 7, imm);
            return Ok(InterruptOutcome::Continue);
        }

        // MOV r16, imm16 (B8..BF)
        if (0xB8..=0xBF).contains(&op) {
            let imm = self.fetch16();
            self.set_reg16(op & 7, imm);
            return Ok(InterruptOutcome::Continue);
        }

        // FPU ESC D8..DF (8087 coprocessor)
        if (0xD8..=0xDF).contains(&op) {
            self.execute_fpu(op, seg_override);
            return Ok(InterruptOutcome::Continue);
        }

        match op {
            0x06 => { let v = self.regs.es; self.push16(v); Ok(InterruptOutcome::Continue) }
            0x07 => { self.regs.es = self.pop16(); Ok(InterruptOutcome::Continue) }
            0x0E => { let v = self.regs.cs; self.push16(v); Ok(InterruptOutcome::Continue) }
            0x0F => { self.regs.cs = self.pop16(); Ok(InterruptOutcome::Continue) }
            0x16 => { let v = self.regs.ss; self.push16(v); Ok(InterruptOutcome::Continue) }
            0x17 => { self.regs.ss = self.pop16(); Ok(InterruptOutcome::Continue) }
            0x1E => { let v = self.regs.ds; self.push16(v); Ok(InterruptOutcome::Continue) }
            0x1F => { self.regs.ds = self.pop16(); Ok(InterruptOutcome::Continue) }

            0x27 => {
                // DAA
                let mut al = (self.regs.ax & 0xFF) as u8;
                let old_al = al;
                let old_cf = self.get_flag(flag_masks::CF);
                // The 8086 compares with 9Fh instead of 99h when AF is already set.
                let limit = if self.get_flag(flag_masks::AF) { 0x9F } else { 0x99 };
                let mut new_cf = false;
                if (old_al & 0x0F) > 9 || self.get_flag(flag_masks::AF) {
                    let sum = (al as u16) + 6;
                    al = (sum & 0xFF) as u8;
                    new_cf = old_cf || sum > 0xFF;
                    self.set_flag(flag_masks::AF, true);
                } else {
                    self.set_flag(flag_masks::AF, false);
                }
                if old_al > limit || old_cf {
                    al = al.wrapping_add(0x60);
                    new_cf = true;
                }
                self.set_flag(flag_masks::CF, new_cf);
                self.set_szp8(al);
                self.set_reg8(0, al);
                Ok(InterruptOutcome::Continue)
            }

            0x2F => {
                // DAS
                let mut al = (self.regs.ax & 0xFF) as u8;
                let old_al = al;
                let old_cf = self.get_flag(flag_masks::CF);
                // The 8086 compares with 9Fh instead of 99h when AF is already set.
                let limit = if self.get_flag(flag_masks::AF) { 0x9F } else { 0x99 };
                let mut new_cf = false;
                if (old_al & 0x0F) > 9 || self.get_flag(flag_masks::AF) {
                    al = al.wrapping_sub(6); // the 8086 ignores a borrow here, later CPUs set CF
                    self.set_flag(flag_masks::AF, true);
                } else {
                    self.set_flag(flag_masks::AF, false);
                }
                if old_al > limit || old_cf {
                    al = al.wrapping_sub(0x60);
                    new_cf = true;
                }
                self.set_flag(flag_masks::CF, new_cf);
                self.set_szp8(al);
                self.set_reg8(0, al);
                Ok(InterruptOutcome::Continue)
            }

            0x37 => {
                // AAA
                let mut al = (self.regs.ax & 0xFF) as u8;
                let mut ah = ((self.regs.ax >> 8) & 0xFF) as u8;
                if (al & 0x0F) > 9 || self.get_flag(flag_masks::AF) {
                    al = al.wrapping_add(6) & 0x0F;
                    ah = ah.wrapping_add(1);
                    self.set_flag(flag_masks::AF, true);
                    self.set_flag(flag_masks::CF, true);
                } else {
                    al &= 0x0F;
                    self.set_flag(flag_masks::AF, false);
                    self.set_flag(flag_masks::CF, false);
                }
                self.regs.ax = ((ah as u16) << 8) | (al as u16);
                Ok(InterruptOutcome::Continue)
            }

            0x3F => {
                // AAS
                let mut al = (self.regs.ax & 0xFF) as u8;
                let mut ah = ((self.regs.ax >> 8) & 0xFF) as u8;
                if (al & 0x0F) > 9 || self.get_flag(flag_masks::AF) {
                    al = al.wrapping_sub(6) & 0x0F;
                    ah = ah.wrapping_sub(1);
                    self.set_flag(flag_masks::AF, true);
                    self.set_flag(flag_masks::CF, true);
                } else {
                    al &= 0x0F;
                    self.set_flag(flag_masks::AF, false);
                    self.set_flag(flag_masks::CF, false);
                }
                self.regs.ax = ((ah as u16) << 8) | (al as u16);
                Ok(InterruptOutcome::Continue)
            }

            // 80186 instructions
            0x60 => {
                // PUSHA
                let temp_sp = self.regs.sp;
                let (ax, cx, dx, bx, bp, si, di) = (
                    self.regs.ax, self.regs.cx, self.regs.dx, self.regs.bx,
                    self.regs.bp, self.regs.si, self.regs.di,
                );
                self.push16(ax);
                self.push16(cx);
                self.push16(dx);
                self.push16(bx);
                self.push16(temp_sp);
                self.push16(bp);
                self.push16(si);
                self.push16(di);
                Ok(InterruptOutcome::Continue)
            }
            0x61 => {
                // POPA
                self.regs.di = self.pop16();
                self.regs.si = self.pop16();
                self.regs.bp = self.pop16();
                let _ = self.pop16(); // discard SP
                self.regs.bx = self.pop16();
                self.regs.dx = self.pop16();
                self.regs.cx = self.pop16();
                self.regs.ax = self.pop16();
                Ok(InterruptOutcome::Continue)
            }
            0x62 => {
                // BOUND r16, m16&16
                let m = self.decode_modrm_addr(seg_override);
                let val = self.get_reg16(m.reg) as i16;
                let lo = self.read_mem16(m.seg, m.off) as i16;
                let hi = self.read_mem16(m.seg, m.off.wrapping_add(2)) as i16;
                if val < lo || val > hi {
                    return Ok(self.invoke_interrupt(5, start_ip));
                }
                Ok(InterruptOutcome::Continue)
            }
            0x68 => {
                let imm = self.fetch16();
                self.push16(imm);
                Ok(InterruptOutcome::Continue)
            }
            0x6A => {
                let imm = self.fetch8() as i8 as i16 as u16;
                self.push16(imm);
                Ok(InterruptOutcome::Continue)
            }
            0x69 => {
                // IMUL r16, r/m16, imm16
                let m = self.decode_modrm_addr(seg_override);
                let a = self.read_rm16(m) as i16 as i32;
                let b = self.fetch16() as i16 as i32;
                let prod = a * b;
                self.set_reg16(m.reg, (prod & 0xFFFF) as u16);
                let ovf = !(-32768..=32767).contains(&prod);
                self.set_flag(flag_masks::CF, ovf);
                self.set_flag(flag_masks::OF, ovf);
                Ok(InterruptOutcome::Continue)
            }
            0x6B => {
                // IMUL r16, r/m16, imm8
                let m = self.decode_modrm_addr(seg_override);
                let a = self.read_rm16(m) as i16 as i32;
                let b = self.fetch8() as i8 as i32;
                let prod = a * b;
                self.set_reg16(m.reg, (prod & 0xFFFF) as u16);
                let ovf = !(-32768..=32767).contains(&prod);
                self.set_flag(flag_masks::CF, ovf);
                self.set_flag(flag_masks::OF, ovf);
                Ok(InterruptOutcome::Continue)
            }
            0x6C..=0x6F => {
                // INSB / INSW / OUTSB / OUTSW
                let is_word = op == 0x6D || op == 0x6F;
                let is_in = op == 0x6C || op == 0x6D;
                let step_val: i16 = (if is_word { 2 } else { 1 })
                    * (if self.get_flag(flag_masks::DF) { -1 } else { 1 });
                let step_u16 = step_val as u16;
                let src_seg = seg_override.unwrap_or(self.regs.ds);
                let count = if rep_prefix.is_some() { self.regs.cx } else { 1 };
                for _ in 0..count {
                    if is_in {
                        if is_word {
                            let v = self.read_port16(self.regs.dx);
                            self.write_mem16(self.regs.es, self.regs.di, v);
                        } else {
                            let v = self.read_port8(self.regs.dx);
                            self.write_mem8(self.regs.es, self.regs.di, v);
                        }
                        self.regs.di = self.regs.di.wrapping_add(step_u16);
                    } else {
                        if is_word {
                            let v = self.read_mem16(src_seg, self.regs.si);
                            self.write_port16(self.regs.dx, v);
                        } else {
                            let v = self.read_mem8(src_seg, self.regs.si);
                            self.write_port8(self.regs.dx, v);
                        }
                        self.regs.si = self.regs.si.wrapping_add(step_u16);
                    }
                    if rep_prefix.is_some() {
                        self.regs.cx = self.regs.cx.wrapping_sub(1);
                    }
                }
                Ok(InterruptOutcome::Continue)
            }

            // Immediate ALU 80..83
            0x80 | 0x82 => {
                let m = self.decode_modrm_addr(seg_override);
                let imm = self.fetch8();
                let lhs = self.read_rm8(m);
                let res = self.alu8(m.reg, lhs, imm);
                if m.reg != 7 {
                    self.write_rm8(m, res);
                }
                Ok(InterruptOutcome::Continue)
            }
            0x81 => {
                let m = self.decode_modrm_addr(seg_override);
                let imm = self.fetch16();
                let lhs = self.read_rm16(m);
                let res = self.alu16(m.reg, lhs, imm);
                if m.reg != 7 {
                    self.write_rm16(m, res);
                }
                Ok(InterruptOutcome::Continue)
            }
            0x83 => {
                let m = self.decode_modrm_addr(seg_override);
                let imm = self.fetch8() as i8 as i16 as u16;
                let lhs = self.read_rm16(m);
                let res = self.alu16(m.reg, lhs, imm);
                if m.reg != 7 {
                    self.write_rm16(m, res);
                }
                Ok(InterruptOutcome::Continue)
            }

            0x84 => {
                let m = self.decode_modrm_addr(seg_override);
                let a = self.read_rm8(m);
                let b = self.get_reg8(m.reg);
                self.alu8(4, a, b);
                Ok(InterruptOutcome::Continue)
            }
            0x85 => {
                let m = self.decode_modrm_addr(seg_override);
                let a = self.read_rm16(m);
                let b = self.get_reg16(m.reg);
                self.alu16(4, a, b);
                Ok(InterruptOutcome::Continue)
            }
            0x86 => {
                let m = self.decode_modrm_addr(seg_override);
                let a = self.read_rm8(m);
                let b = self.get_reg8(m.reg);
                self.write_rm8(m, b);
                self.set_reg8(m.reg, a);
                Ok(InterruptOutcome::Continue)
            }
            0x87 => {
                let m = self.decode_modrm_addr(seg_override);
                let a = self.read_rm16(m);
                let b = self.get_reg16(m.reg);
                self.write_rm16(m, b);
                self.set_reg16(m.reg, a);
                Ok(InterruptOutcome::Continue)
            }
            0x88 => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.get_reg8(m.reg);
                self.write_rm8(m, v);
                Ok(InterruptOutcome::Continue)
            }
            0x89 => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.get_reg16(m.reg);
                self.write_rm16(m, v);
                Ok(InterruptOutcome::Continue)
            }
            0x8A => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.read_rm8(m);
                self.set_reg8(m.reg, v);
                Ok(InterruptOutcome::Continue)
            }
            0x8B => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.read_rm16(m);
                self.set_reg16(m.reg, v);
                Ok(InterruptOutcome::Continue)
            }
            0x8C => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.get_sreg(m.reg & 3);
                self.write_rm16(m, v);
                Ok(InterruptOutcome::Continue)
            }
            0x8D => {
                // LEA
                let m = self.decode_modrm_addr(seg_override);
                self.set_reg16(m.reg, m.off);
                Ok(InterruptOutcome::Continue)
            }
            0x8E => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.read_rm16(m);
                self.set_sreg(m.reg & 3, v);
                Ok(InterruptOutcome::Continue)
            }
            0x8F => {
                // POP r/m16
                let m = self.decode_modrm_addr(seg_override);
                if m.reg == 0 {
                    let v = self.pop16();
                    self.write_rm16(m, v);
                }
                Ok(InterruptOutcome::Continue)
            }

            0x90 => Ok(InterruptOutcome::Continue), // NOP
            0x98 => {
                // CBW
                let al = (self.regs.ax & 0xFF) as u8;
                self.regs.ax = (al as i8 as i16) as u16;
                Ok(InterruptOutcome::Continue)
            }
            0x99 => {
                // CWD
                self.regs.dx = if (self.regs.ax & 0x8000) != 0 { 0xFFFF } else { 0x0000 };
                Ok(InterruptOutcome::Continue)
            }
            0x9A => {
                // CALL far
                let new_off = self.fetch16();
                let new_seg = self.fetch16();
                let cs = self.regs.cs;
                let ip = self.regs.ip;
                self.push16(cs);
                self.push16(ip);
                self.regs.cs = new_seg;
                self.regs.ip = new_off;
                Ok(InterruptOutcome::Continue)
            }
            0x9B => {
                self.fpu.last_op = "FWAIT".to_string();
                Ok(InterruptOutcome::Continue)
            } // FWAIT / WAIT
            0x9C => {
                let f = self.regs.flags;
                self.push16(f);
                Ok(InterruptOutcome::Continue)
            }
            0x9D => {
                let f = self.pop16();
                self.regs.flags = (f & 0x0FD5) | flag_masks::BASE_8086;
                Ok(InterruptOutcome::Continue)
            }
            0x9E => {
                // SAHF
                let ah = (self.regs.ax >> 8) & 0xFF;
                self.regs.flags = (self.regs.flags & !0x00D5) | (ah & 0x00D5) | flag_masks::BASE_8086;
                Ok(InterruptOutcome::Continue)
            }
            0x9F => {
                // LAHF
                let low = (self.regs.flags & 0x00D5) | flag_masks::BASE_8086;
                self.regs.ax = (self.regs.ax & 0x00FF) | (low << 8);
                Ok(InterruptOutcome::Continue)
            }

            0xA0 => {
                let off = self.fetch16();
                let seg = seg_override.unwrap_or(self.regs.ds);
                let v = self.read_mem8(seg, off);
                self.set_reg8(0, v);
                Ok(InterruptOutcome::Continue)
            }
            0xA1 => {
                let off = self.fetch16();
                let seg = seg_override.unwrap_or(self.regs.ds);
                self.regs.ax = self.read_mem16(seg, off);
                Ok(InterruptOutcome::Continue)
            }
            0xA2 => {
                let off = self.fetch16();
                let seg = seg_override.unwrap_or(self.regs.ds);
                self.write_mem8(seg, off, (self.regs.ax & 0xFF) as u8);
                Ok(InterruptOutcome::Continue)
            }
            0xA3 => {
                let off = self.fetch16();
                let seg = seg_override.unwrap_or(self.regs.ds);
                self.write_mem16(seg, off, self.regs.ax);
                Ok(InterruptOutcome::Continue)
            }

            // String operations
            0xA4 | 0xA5 => {
                // MOVSB / MOVSW
                let is_word = op == 0xA5;
                let delta = ((if is_word { 2i16 } else { 1i16 })
                    * (if self.get_flag(flag_masks::DF) { -1 } else { 1 })) as u16;
                let src_seg = seg_override.unwrap_or(self.regs.ds);
                let count = if rep_prefix.is_some() { self.regs.cx } else { 1 };
                for _ in 0..count {
                    if is_word {
                        let v = self.read_mem16(src_seg, self.regs.si);
                        self.write_mem16(self.regs.es, self.regs.di, v);
                    } else {
                        let v = self.read_mem8(src_seg, self.regs.si);
                        self.write_mem8(self.regs.es, self.regs.di, v);
                    }
                    self.regs.si = self.regs.si.wrapping_add(delta);
                    self.regs.di = self.regs.di.wrapping_add(delta);
                    if rep_prefix.is_some() {
                        self.regs.cx = self.regs.cx.wrapping_sub(1);
                    }
                }
                Ok(InterruptOutcome::Continue)
            }
            0xA6 | 0xA7 => {
                // CMPSB / CMPSW
                let is_word = op == 0xA7;
                let delta = ((if is_word { 2i16 } else { 1i16 })
                    * (if self.get_flag(flag_masks::DF) { -1 } else { 1 })) as u16;
                let src_seg = seg_override.unwrap_or(self.regs.ds);
                let count = if rep_prefix.is_some() { self.regs.cx } else { 1 };
                for _ in 0..count {
                    if is_word {
                        let a = self.read_mem16(src_seg, self.regs.si);
                        let b = self.read_mem16(self.regs.es, self.regs.di);
                        self.alu16(7, a, b);
                    } else {
                        let a = self.read_mem8(src_seg, self.regs.si);
                        let b = self.read_mem8(self.regs.es, self.regs.di);
                        self.alu8(7, a, b);
                    }
                    self.regs.si = self.regs.si.wrapping_add(delta);
                    self.regs.di = self.regs.di.wrapping_add(delta);
                    if let Some(rp) = rep_prefix {
                        self.regs.cx = self.regs.cx.wrapping_sub(1);
                        let zf = self.get_flag(flag_masks::ZF);
                        if (rp == 0xF3 && !zf) || (rp == 0xF2 && zf) {
                            break;
                        }
                    }
                }
                Ok(InterruptOutcome::Continue)
            }
            0xA8 => {
                let imm = self.fetch8();
                self.alu8(4, (self.regs.ax & 0xFF) as u8, imm);
                Ok(InterruptOutcome::Continue)
            }
            0xA9 => {
                let imm = self.fetch16();
                self.alu16(4, self.regs.ax, imm);
                Ok(InterruptOutcome::Continue)
            }
            0xAA | 0xAB => {
                // STOSB / STOSW
                let is_word = op == 0xAB;
                let delta = ((if is_word { 2i16 } else { 1i16 })
                    * (if self.get_flag(flag_masks::DF) { -1 } else { 1 })) as u16;
                let count = if rep_prefix.is_some() { self.regs.cx } else { 1 };
                for _ in 0..count {
                    if is_word {
                        self.write_mem16(self.regs.es, self.regs.di, self.regs.ax);
                    } else {
                        self.write_mem8(self.regs.es, self.regs.di, (self.regs.ax & 0xFF) as u8);
                    }
                    self.regs.di = self.regs.di.wrapping_add(delta);
                    if rep_prefix.is_some() {
                        self.regs.cx = self.regs.cx.wrapping_sub(1);
                    }
                }
                Ok(InterruptOutcome::Continue)
            }
            0xAC | 0xAD => {
                // LODSB / LODSW
                let is_word = op == 0xAD;
                let delta = ((if is_word { 2i16 } else { 1i16 })
                    * (if self.get_flag(flag_masks::DF) { -1 } else { 1 })) as u16;
                let src_seg = seg_override.unwrap_or(self.regs.ds);
                let count = if rep_prefix.is_some() { self.regs.cx } else { 1 };
                for _ in 0..count {
                    if is_word {
                        self.regs.ax = self.read_mem16(src_seg, self.regs.si);
                    } else {
                        let v = self.read_mem8(src_seg, self.regs.si);
                        self.set_reg8(0, v);
                    }
                    self.regs.si = self.regs.si.wrapping_add(delta);
                    if rep_prefix.is_some() {
                        self.regs.cx = self.regs.cx.wrapping_sub(1);
                    }
                }
                Ok(InterruptOutcome::Continue)
            }
            0xAE | 0xAF => {
                // SCASB / SCASW
                let is_word = op == 0xAF;
                let delta = ((if is_word { 2i16 } else { 1i16 })
                    * (if self.get_flag(flag_masks::DF) { -1 } else { 1 })) as u16;
                let count = if rep_prefix.is_some() { self.regs.cx } else { 1 };
                for _ in 0..count {
                    if is_word {
                        let b = self.read_mem16(self.regs.es, self.regs.di);
                        self.alu16(7, self.regs.ax, b);
                    } else {
                        let b = self.read_mem8(self.regs.es, self.regs.di);
                        self.alu8(7, (self.regs.ax & 0xFF) as u8, b);
                    }
                    self.regs.di = self.regs.di.wrapping_add(delta);
                    if let Some(rp) = rep_prefix {
                        self.regs.cx = self.regs.cx.wrapping_sub(1);
                        let zf = self.get_flag(flag_masks::ZF);
                        if (rp == 0xF3 && !zf) || (rp == 0xF2 && zf) {
                            break;
                        }
                    }
                }
                Ok(InterruptOutcome::Continue)
            }

            // 80186 shift/rotate imm8
            0xC0 => {
                let m = self.decode_modrm_addr(seg_override);
                let cnt = self.fetch8() & 0x1F; // the 80186 masks the count, the 8086 (D2/D3) does not
                let v = self.read_rm8(m);
                let r = self.shift8(m.reg, v, cnt);
                self.write_rm8(m, r);
                Ok(InterruptOutcome::Continue)
            }
            0xC1 => {
                let m = self.decode_modrm_addr(seg_override);
                let cnt = self.fetch8() & 0x1F; // the 80186 masks the count, the 8086 (D2/D3) does not
                let v = self.read_rm16(m);
                let r = self.shift16(m.reg, v, cnt);
                self.write_rm16(m, r);
                Ok(InterruptOutcome::Continue)
            }

            0xC2 => {
                // RET imm16
                let pop_bytes = self.fetch16();
                self.regs.ip = self.pop16();
                self.regs.sp = self.regs.sp.wrapping_add(pop_bytes);
                Ok(InterruptOutcome::Continue)
            }
            0xC3 => {
                // RET
                self.regs.ip = self.pop16();
                Ok(InterruptOutcome::Continue)
            }
            0xC4 => {
                // LES
                let m = self.decode_modrm_addr(seg_override);
                let off_val = self.read_mem16(m.seg, m.off);
                let seg_val = self.read_mem16(m.seg, m.off.wrapping_add(2));
                self.set_reg16(m.reg, off_val);
                self.regs.es = seg_val;
                Ok(InterruptOutcome::Continue)
            }
            0xC5 => {
                // LDS
                let m = self.decode_modrm_addr(seg_override);
                let off_val = self.read_mem16(m.seg, m.off);
                let seg_val = self.read_mem16(m.seg, m.off.wrapping_add(2));
                self.set_reg16(m.reg, off_val);
                self.regs.ds = seg_val;
                Ok(InterruptOutcome::Continue)
            }
            0xC6 => {
                // MOV r/m8, imm8
                let m = self.decode_modrm_addr(seg_override);
                let imm = self.fetch8();
                self.write_rm8(m, imm);
                Ok(InterruptOutcome::Continue)
            }
            0xC7 => {
                // MOV r/m16, imm16
                let m = self.decode_modrm_addr(seg_override);
                let imm = self.fetch16();
                self.write_rm16(m, imm);
                Ok(InterruptOutcome::Continue)
            }
            0xC8 => {
                // ENTER size, nestingLevel
                let frame_size = self.fetch16();
                let level = self.fetch8() & 0x1F;
                let bp = self.regs.bp;
                self.push16(bp);
                let frame_ptr = self.regs.sp;
                if level > 0 {
                    for _ in 1..level {
                        self.regs.bp = self.regs.bp.wrapping_sub(2);
                        let v = self.read_mem16(self.regs.ss, self.regs.bp);
                        self.push16(v);
                    }
                    self.push16(frame_ptr);
                }
                self.regs.bp = frame_ptr;
                self.regs.sp = self.regs.sp.wrapping_sub(frame_size);
                Ok(InterruptOutcome::Continue)
            }
            0xC9 => {
                // LEAVE
                self.regs.sp = self.regs.bp;
                self.regs.bp = self.pop16();
                Ok(InterruptOutcome::Continue)
            }
            0xCA => {
                // RETF imm16
                let pop_bytes = self.fetch16();
                self.regs.ip = self.pop16();
                self.regs.cs = self.pop16();
                self.regs.sp = self.regs.sp.wrapping_add(pop_bytes);
                Ok(InterruptOutcome::Continue)
            }
            0xCB => {
                // RETF
                self.regs.ip = self.pop16();
                self.regs.cs = self.pop16();
                Ok(InterruptOutcome::Continue)
            }
            0xCC => Ok(self.invoke_interrupt(3, start_ip)),
            0xCD => {
                let int_num = self.fetch8();
                Ok(self.invoke_interrupt(int_num, start_ip))
            }
            0xCE => {
                if self.get_flag(flag_masks::OF) {
                    return Ok(self.invoke_interrupt(4, start_ip));
                }
                Ok(InterruptOutcome::Continue)
            }
            0xCF => {
                // IRET
                self.regs.ip = self.pop16();
                self.regs.cs = self.pop16();
                let f = self.pop16();
                self.regs.flags = (f & 0x0FD5) | flag_masks::BASE_8086;
                Ok(InterruptOutcome::Continue)
            }

            // Shifts D0..D3
            0xD0 => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.read_rm8(m);
                let r = self.shift8(m.reg, v, 1);
                self.write_rm8(m, r);
                Ok(InterruptOutcome::Continue)
            }
            0xD1 => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.read_rm16(m);
                let r = self.shift16(m.reg, v, 1);
                self.write_rm16(m, r);
                Ok(InterruptOutcome::Continue)
            }
            0xD2 => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.read_rm8(m);
                let cnt = (self.regs.cx & 0xFF) as u8;
                let r = self.shift8(m.reg, v, cnt);
                self.write_rm8(m, r);
                Ok(InterruptOutcome::Continue)
            }
            0xD3 => {
                let m = self.decode_modrm_addr(seg_override);
                let v = self.read_rm16(m);
                let cnt = (self.regs.cx & 0xFF) as u8;
                let r = self.shift16(m.reg, v, cnt);
                self.write_rm16(m, r);
                Ok(InterruptOutcome::Continue)
            }

            0xD4 => {
                // AAM
                let base = self.fetch8();
                if base == 0 {
                    return Ok(self.invoke_interrupt(0, start_ip));
                }
                let al = (self.regs.ax & 0xFF) as u8;
                let ah = al / base;
                let rem = al % base;
                self.regs.ax = ((ah as u16) << 8) | (rem as u16);
                self.set_szp8(rem);
                Ok(InterruptOutcome::Continue)
            }
            0xD5 => {
                // AAD
                let base = self.fetch8();
                let al = (self.regs.ax & 0xFF) as u8;
                let ah = ((self.regs.ax >> 8) & 0xFF) as u8;
                let res = ah.wrapping_mul(base).wrapping_add(al);
                self.regs.ax = res as u16;
                self.set_szp8(res);
                Ok(InterruptOutcome::Continue)
            }
            0xD6 => {
                // SALC
                let v = if self.get_flag(flag_masks::CF) { 0xFF } else { 0x00 };
                self.set_reg8(0, v);
                Ok(InterruptOutcome::Continue)
            }
            0xD7 => {
                // XLATB
                let seg = seg_override.unwrap_or(self.regs.ds);
                let off = self.regs.bx.wrapping_add(self.regs.ax & 0xFF);
                let v = self.read_mem8(seg, off);
                self.set_reg8(0, v);
                Ok(InterruptOutcome::Continue)
            }

            // Loops & JCXZ
            0xE0 => {
                // LOOPNZ
                let disp = self.fetch8() as i8 as i16 as u16;
                self.regs.cx = self.regs.cx.wrapping_sub(1);
                if self.regs.cx != 0 && !self.get_flag(flag_masks::ZF) {
                    self.regs.ip = self.regs.ip.wrapping_add(disp);
                }
                Ok(InterruptOutcome::Continue)
            }
            0xE1 => {
                // LOOPZ
                let disp = self.fetch8() as i8 as i16 as u16;
                self.regs.cx = self.regs.cx.wrapping_sub(1);
                if self.regs.cx != 0 && self.get_flag(flag_masks::ZF) {
                    self.regs.ip = self.regs.ip.wrapping_add(disp);
                }
                Ok(InterruptOutcome::Continue)
            }
            0xE2 => {
                // LOOP
                let disp = self.fetch8() as i8 as i16 as u16;
                self.regs.cx = self.regs.cx.wrapping_sub(1);
                if self.regs.cx != 0 {
                    self.regs.ip = self.regs.ip.wrapping_add(disp);
                }
                Ok(InterruptOutcome::Continue)
            }
            0xE3 => {
                // JCXZ
                let disp = self.fetch8() as i8 as i16 as u16;
                if self.regs.cx == 0 {
                    self.regs.ip = self.regs.ip.wrapping_add(disp);
                }
                Ok(InterruptOutcome::Continue)
            }

            // IN / OUT
            0xE4 => {
                let p = self.fetch8() as u16;
                let v = self.read_port8(p);
                self.set_reg8(0, v);
                Ok(InterruptOutcome::Continue)
            }
            0xE5 => {
                let p = self.fetch8() as u16;
                self.regs.ax = self.read_port16(p);
                Ok(InterruptOutcome::Continue)
            }
            0xE6 => {
                let p = self.fetch8() as u16;
                self.write_port8(p, (self.regs.ax & 0xFF) as u8);
                Ok(InterruptOutcome::Continue)
            }
            0xE7 => {
                let p = self.fetch8() as u16;
                self.write_port16(p, self.regs.ax);
                Ok(InterruptOutcome::Continue)
            }
            0xEC => {
                let v = self.read_port8(self.regs.dx);
                self.set_reg8(0, v);
                Ok(InterruptOutcome::Continue)
            }
            0xED => {
                self.regs.ax = self.read_port16(self.regs.dx);
                Ok(InterruptOutcome::Continue)
            }
            0xEE => {
                self.write_port8(self.regs.dx, (self.regs.ax & 0xFF) as u8);
                Ok(InterruptOutcome::Continue)
            }
            0xEF => {
                self.write_port16(self.regs.dx, self.regs.ax);
                Ok(InterruptOutcome::Continue)
            }

            0xE8 => {
                // CALL rel16
                let disp = self.fetch16();
                let ip = self.regs.ip;
                self.push16(ip);
                self.regs.ip = self.regs.ip.wrapping_add(disp);
                Ok(InterruptOutcome::Continue)
            }
            0xE9 => {
                // JMP rel16
                let disp = self.fetch16();
                self.regs.ip = self.regs.ip.wrapping_add(disp);
                Ok(InterruptOutcome::Continue)
            }
            0xEA => {
                // JMP far
                let new_off = self.fetch16();
                let new_seg = self.fetch16();
                self.regs.cs = new_seg;
                self.regs.ip = new_off;
                Ok(InterruptOutcome::Continue)
            }
            0xEB => {
                // JMP rel8
                let disp = self.fetch8() as i8 as i16 as u16;
                self.regs.ip = self.regs.ip.wrapping_add(disp);
                Ok(InterruptOutcome::Continue)
            }

            0xF4 => Ok(InterruptOutcome::Halt),
            0xF5 => {
                let cf = !self.get_flag(flag_masks::CF);
                self.set_flag(flag_masks::CF, cf);
                Ok(InterruptOutcome::Continue)
            }

            // Group 3 F6 (8-bit)
            0xF6 => {
                let m = self.decode_modrm_addr(seg_override);
                let val = self.read_rm8(m);
                match m.reg {
                    0 | 1 => {
                        let imm = self.fetch8();
                        self.alu8(4, val, imm);
                    }
                    2 => self.write_rm8(m, !val),
                    3 => {
                        let res = self.alu8(5, 0, val);
                        self.write_rm8(m, res);
                    }
                    4 => {
                        // MUL
                        let prod = ((self.regs.ax & 0xFF) as u16) * (val as u16);
                        self.regs.ax = prod;
                        let ovf = (prod >> 8) != 0;
                        self.set_flag(flag_masks::CF, ovf);
                        self.set_flag(flag_masks::OF, ovf);
                    }
                    5 => {
                        // IMUL
                        let prod = ((self.regs.ax & 0xFF) as u8 as i8 as i16) * (val as i8 as i16);
                        self.regs.ax = prod as u16;
                        let ovf = !(-128..=127).contains(&prod);
                        self.set_flag(flag_masks::CF, ovf);
                        self.set_flag(flag_masks::OF, ovf);
                    }
                    6 => {
                        // DIV
                        if val == 0 {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        let q = self.regs.ax / (val as u16);
                        let r = self.regs.ax % (val as u16);
                        if q > 0xFF {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        self.regs.ax = ((r & 0xFF) << 8) | (q & 0xFF);
                    }
                    7 => {
                        // IDIV (using i32 to prevent i16::MIN / -1 Rust panic)
                        let d = val as i8 as i32;
                        if d == 0 {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        let num = self.regs.ax as i16 as i32;
                        let q = num / d;
                        let r = num % d;
                        // Intel 8086 manual: the quotient range is -127..127, -128 raises INT 0.
                        if !(-127..=127).contains(&q) {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        self.regs.ax = (((r as u8) as u16) << 8) | ((q as u8) as u16);
                    }
                    _ => {}
                }
                Ok(InterruptOutcome::Continue)
            }

            // Group 3 F7 (16-bit)
            0xF7 => {
                let m = self.decode_modrm_addr(seg_override);
                let val = self.read_rm16(m);
                match m.reg {
                    0 | 1 => {
                        let imm = self.fetch16();
                        self.alu16(4, val, imm);
                    }
                    2 => self.write_rm16(m, !val),
                    3 => {
                        let res = self.alu16(5, 0, val);
                        self.write_rm16(m, res);
                    }
                    4 => {
                        // MUL
                        let prod = (self.regs.ax as u32) * (val as u32);
                        self.regs.ax = (prod & 0xFFFF) as u16;
                        self.regs.dx = ((prod >> 16) & 0xFFFF) as u16;
                        let ovf = self.regs.dx != 0;
                        self.set_flag(flag_masks::CF, ovf);
                        self.set_flag(flag_masks::OF, ovf);
                    }
                    5 => {
                        // IMUL
                        let prod = (self.regs.ax as i16 as i32) * (val as i16 as i32);
                        self.regs.ax = (prod & 0xFFFF) as u16;
                        self.regs.dx = ((prod >> 16) & 0xFFFF) as u16;
                        let ovf = !(-32768..=32767).contains(&prod);
                        self.set_flag(flag_masks::CF, ovf);
                        self.set_flag(flag_masks::OF, ovf);
                    }
                    6 => {
                        // DIV
                        if val == 0 {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        let num = ((self.regs.dx as u32) << 16) | (self.regs.ax as u32);
                        let q = num / (val as u32);
                        let r = num % (val as u32);
                        if q > 0xFFFF {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        self.regs.ax = q as u16;
                        self.regs.dx = r as u16;
                    }
                    7 => {
                        // IDIV (using i64 to prevent i32::MIN / -1 Rust panic)
                        let d = val as i16 as i64;
                        if d == 0 {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        let num = ((self.regs.dx as i16 as i64) * 65536) + (self.regs.ax as i64);
                        let q = num / d;
                        let r = num % d;
                        if !(-32767..=32767).contains(&q) {
                            return Ok(self.invoke_interrupt(0, start_ip));
                        }
                        self.regs.ax = (q & 0xFFFF) as u16;
                        self.regs.dx = (r & 0xFFFF) as u16;
                    }
                    _ => {}
                }
                Ok(InterruptOutcome::Continue)
            }

            0xF8 => { self.set_flag(flag_masks::CF, false); Ok(InterruptOutcome::Continue) }
            0xF9 => { self.set_flag(flag_masks::CF, true); Ok(InterruptOutcome::Continue) }
            0xFA => { self.set_flag(flag_masks::IF, false); Ok(InterruptOutcome::Continue) }
            0xFB => { self.set_flag(flag_masks::IF, true); Ok(InterruptOutcome::Continue) }
            0xFC => { self.set_flag(flag_masks::DF, false); Ok(InterruptOutcome::Continue) }
            0xFD => { self.set_flag(flag_masks::DF, true); Ok(InterruptOutcome::Continue) }

            0xFE => {
                let m = self.decode_modrm_addr(seg_override);
                if m.reg == 0 {
                    let v = self.read_rm8(m);
                    let r = self.inc8(v);
                    self.write_rm8(m, r);
                } else if m.reg == 1 {
                    let v = self.read_rm8(m);
                    let r = self.dec8(v);
                    self.write_rm8(m, r);
                }
                Ok(InterruptOutcome::Continue)
            }

            0xFF => {
                let m = self.decode_modrm_addr(seg_override);
                match m.reg {
                    0 => {
                        let v = self.read_rm16(m);
                        let r = self.inc16(v);
                        self.write_rm16(m, r);
                    }
                    1 => {
                        let v = self.read_rm16(m);
                        let r = self.dec16(v);
                        self.write_rm16(m, r);
                    }
                    2 => {
                        let target = self.read_rm16(m);
                        let ip = self.regs.ip;
                        self.push16(ip);
                        self.regs.ip = target;
                    }
                    3 => {
                        let new_off = self.read_mem16(m.seg, m.off);
                        let new_seg = self.read_mem16(m.seg, m.off.wrapping_add(2));
                        let cs = self.regs.cs;
                        let ip = self.regs.ip;
                        self.push16(cs);
                        self.push16(ip);
                        self.regs.cs = new_seg;
                        self.regs.ip = new_off;
                    }
                    4 => {
                        self.regs.ip = self.read_rm16(m);
                    }
                    5 => {
                        let new_off = self.read_mem16(m.seg, m.off);
                        let new_seg = self.read_mem16(m.seg, m.off.wrapping_add(2));
                        self.regs.cs = new_seg;
                        self.regs.ip = new_off;
                    }
                    6 => {
                        let mut v = self.read_rm16(m);
                        if m.mod_bits == 3 && m.rm == 4 {
                            v = v.wrapping_sub(2); // PUSH SP stores the decremented SP
                        }
                        self.push16(v);
                    }
                    _ => {}
                }
                Ok(InterruptOutcome::Continue)
            }

            _ => Err(format!(
                "Invalid/unimplemented opcode 0x{:02X} at {}:{}",
                op,
                hex4(self.regs.cs),
                hex4(start_ip)
            )),
        }
    }

    // --- Stop-on-Condition Expression Evaluator ---

    // --- 8087 FPU Coprocessor ---

    fn fpu_sync_top(&mut self) {
        self.fpu.status_word = (self.fpu.status_word & !(0x07 << 11)) | (((self.fpu.top & 7) as u16) << 11);
    }

    fn fpu_set_tag(&mut self, phys_reg: u8, tag: u16) {
        let shift = (phys_reg & 7) * 2;
        self.fpu.tag_word = (self.fpu.tag_word & !(0x03 << shift)) | ((tag & 0x03) << shift);
    }

    fn fpu_classify_tag(v: f64) -> u16 {
        if v == 0.0 {
            1 // zero
        } else if !v.is_finite() {
            2 // special (NaN / Inf)
        } else {
            0 // valid
        }
    }

    fn fpu_push(&mut self, val: f64) {
        self.fpu.top = self.fpu.top.wrapping_sub(1) & 7;
        let idx = self.fpu.top as usize;
        self.fpu.st[idx] = val;
        self.fpu_set_tag(self.fpu.top, Self::fpu_classify_tag(val));
        self.fpu_sync_top();
    }

    fn fpu_pop(&mut self) -> f64 {
        let idx = self.fpu.top as usize;
        let val = self.fpu.st[idx];
        self.fpu_set_tag(self.fpu.top, 3); // empty
        self.fpu.top = (self.fpu.top + 1) & 7;
        self.fpu_sync_top();
        val
    }

    fn fpu_st(&self, i: u8) -> f64 {
        self.fpu.st[((self.fpu.top + i) & 7) as usize]
    }

    fn fpu_set_st(&mut self, i: u8, val: f64) {
        let phys = (self.fpu.top + i) & 7;
        self.fpu.st[phys as usize] = val;
        self.fpu_set_tag(phys, Self::fpu_classify_tag(val));
    }

    fn fpu_set_cc(&mut self, c3: bool, c2: bool, c1: bool, c0: bool) {
        let mut sw = self.fpu.status_word & !0x4700;
        if c0 { sw |= 0x0100; }
        if c1 { sw |= 0x0200; }
        if c2 { sw |= 0x0400; }
        if c3 { sw |= 0x4000; }
        self.fpu.status_word = sw;
    }

    fn fpu_compare(&mut self, a: f64, b: f64) {
        if a.is_nan() || b.is_nan() {
            self.fpu_set_cc(true, true, false, true);
        } else if a > b {
            self.fpu_set_cc(false, false, false, false);
        } else if a < b {
            self.fpu_set_cc(false, false, false, true);
        } else {
            self.fpu_set_cc(true, false, false, false);
        }
    }

    fn read_mem_f32(&self, seg: u16, off: u16) -> f64 {
        let b0 = self.read_mem8(seg, off);
        let b1 = self.read_mem8(seg, off.wrapping_add(1));
        let b2 = self.read_mem8(seg, off.wrapping_add(2));
        let b3 = self.read_mem8(seg, off.wrapping_add(3));
        f32::from_le_bytes([b0, b1, b2, b3]) as f64
    }

    fn write_mem_f32(&mut self, seg: u16, off: u16, val: f64) {
        let bytes = (val as f32).to_le_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            self.write_mem8(seg, off.wrapping_add(i as u16), b);
        }
    }

    fn read_mem_f64(&self, seg: u16, off: u16) -> f64 {
        let mut bytes = [0u8; 8];
        for (i, slot) in bytes.iter_mut().enumerate() {
            *slot = self.read_mem8(seg, off.wrapping_add(i as u16));
        }
        f64::from_le_bytes(bytes)
    }

    fn write_mem_f64(&mut self, seg: u16, off: u16, val: f64) {
        let bytes = val.to_le_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            self.write_mem8(seg, off.wrapping_add(i as u16), b);
        }
    }

    fn read_mem_i32(&self, seg: u16, off: u16) -> i32 {
        let b0 = self.read_mem8(seg, off);
        let b1 = self.read_mem8(seg, off.wrapping_add(1));
        let b2 = self.read_mem8(seg, off.wrapping_add(2));
        let b3 = self.read_mem8(seg, off.wrapping_add(3));
        i32::from_le_bytes([b0, b1, b2, b3])
    }

    fn write_mem_i32(&mut self, seg: u16, off: u16, val: i32) {
        let bytes = val.to_le_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            self.write_mem8(seg, off.wrapping_add(i as u16), b);
        }
    }

    fn execute_fpu(&mut self, op: u8, seg_override: Option<u16>) {
        let m = self.decode_modrm_addr(seg_override);
        let modrm = (m.mod_bits << 6) | (m.reg << 3) | m.rm;
        let is_reg = m.mod_bits == 3;
        let i = m.rm;

        match op {
            0xD8 => {
                let rhs = if is_reg { self.fpu_st(i) } else { self.read_mem_f32(m.seg, m.off) };
                let st0 = self.fpu_st(0);
                match m.reg {
                    0 => { self.fpu_set_st(0, st0 + rhs); self.fpu.last_op = "FADD".into(); }
                    1 => { self.fpu_set_st(0, st0 * rhs); self.fpu.last_op = "FMUL".into(); }
                    2 => { self.fpu_compare(st0, rhs); self.fpu.last_op = "FCOM".into(); }
                    3 => { self.fpu_compare(st0, rhs); self.fpu_pop(); self.fpu.last_op = "FCOMP".into(); }
                    4 => { self.fpu_set_st(0, st0 - rhs); self.fpu.last_op = "FSUB".into(); }
                    5 => { self.fpu_set_st(0, rhs - st0); self.fpu.last_op = "FSUBR".into(); }
                    6 => { self.fpu_set_st(0, st0 / rhs); self.fpu.last_op = "FDIV".into(); }
                    7 => { self.fpu_set_st(0, rhs / st0); self.fpu.last_op = "FDIVR".into(); }
                    _ => {}
                }
            }
            0xD9 => {
                if !is_reg {
                    match m.reg {
                        0 => { let v = self.read_mem_f32(m.seg, m.off); self.fpu_push(v); self.fpu.last_op = "FLD m32".into(); }
                        2 => { let v = self.fpu_st(0); self.write_mem_f32(m.seg, m.off, v); self.fpu.last_op = "FST m32".into(); }
                        3 => { let v = self.fpu_pop(); self.write_mem_f32(m.seg, m.off, v); self.fpu.last_op = "FSTP m32".into(); }
                        5 => { self.fpu.control_word = self.read_mem16(m.seg, m.off); self.fpu.last_op = "FLDCW".into(); }
                        7 => { let cw = self.fpu.control_word; self.write_mem16(m.seg, m.off, cw); self.fpu.last_op = "FSTCW".into(); }
                        _ => { self.fpu.last_op = format!("ESC D9 /{}", m.reg); }
                    }
                } else {
                    match modrm {
                        0xC0..=0xC7 => { let v = self.fpu_st(i); self.fpu_push(v); self.fpu.last_op = format!("FLD ST({i})"); }
                        0xC8..=0xCF => {
                            let a = self.fpu_st(0);
                            let b = self.fpu_st(i);
                            self.fpu_set_st(0, b);
                            self.fpu_set_st(i, a);
                            self.fpu.last_op = format!("FXCH ST({i})");
                        }
                        0xD0 => { self.fpu.last_op = "FNOP".into(); }
                        0xE0 => { let v = -self.fpu_st(0); self.fpu_set_st(0, v); self.fpu.last_op = "FCHS".into(); }
                        0xE1 => { let v = self.fpu_st(0).abs(); self.fpu_set_st(0, v); self.fpu.last_op = "FABS".into(); }
                        0xE4 => { let v = self.fpu_st(0); self.fpu_compare(v, 0.0); self.fpu.last_op = "FTST".into(); }
                        0xE8 => { self.fpu_push(1.0); self.fpu.last_op = "FLD1".into(); }
                        0xE9 => { self.fpu_push(10.0_f64.log2()); self.fpu.last_op = "FLDL2T".into(); }
                        0xEA => { self.fpu_push(std::f64::consts::LOG2_E); self.fpu.last_op = "FLDL2E".into(); }
                        0xEB => { self.fpu_push(std::f64::consts::PI); self.fpu.last_op = "FLDPI".into(); }
                        0xEC => { self.fpu_push(2.0_f64.log10()); self.fpu.last_op = "FLDLG2".into(); }
                        0xED => { self.fpu_push(std::f64::consts::LN_2); self.fpu.last_op = "FLDLN2".into(); }
                        0xEE => { self.fpu_push(0.0); self.fpu.last_op = "FLDZ".into(); }
                        0xF0 => { let v = 2.0_f64.powf(self.fpu_st(0)) - 1.0; self.fpu_set_st(0, v); self.fpu.last_op = "F2XM1".into(); }
                        0xF1 => { let x = self.fpu_pop(); let y = self.fpu_st(0); self.fpu_set_st(0, y * x.log2()); self.fpu.last_op = "FYL2X".into(); }
                        0xF2 => { let v = self.fpu_st(0).tan(); self.fpu_set_st(0, v); self.fpu_push(1.0); self.fpu.last_op = "FPTAN".into(); }
                        0xF3 => { let x = self.fpu_pop(); let y = self.fpu_st(0); self.fpu_set_st(0, y.atan2(x)); self.fpu.last_op = "FPATAN".into(); }
                        0xF6 => { self.fpu.top = self.fpu.top.wrapping_sub(1) & 7; self.fpu_sync_top(); self.fpu.last_op = "FDECSTP".into(); }
                        0xF7 => { self.fpu.top = (self.fpu.top + 1) & 7; self.fpu_sync_top(); self.fpu.last_op = "FINCSTP".into(); }
                        0xF8 => { let st1 = self.fpu_st(1); let st0 = self.fpu_st(0); self.fpu_set_st(0, st0 % st1); self.fpu.last_op = "FPREM".into(); }
                        0xFA => { let v = self.fpu_st(0).sqrt(); self.fpu_set_st(0, v); self.fpu.last_op = "FSQRT".into(); }
                        0xFB => { let v = self.fpu_st(0); self.fpu_set_st(0, v.sin()); self.fpu_push(v.cos()); self.fpu.last_op = "FSINCOS".into(); }
                        0xFC => { let v = self.fpu_st(0).round(); self.fpu_set_st(0, v); self.fpu.last_op = "FRNDINT".into(); }
                        0xFD => { let v = self.fpu_st(0) * 2.0_f64.powi(self.fpu_st(1).trunc() as i32); self.fpu_set_st(0, v); self.fpu.last_op = "FSCALE".into(); }
                        0xFE => { let v = self.fpu_st(0).sin(); self.fpu_set_st(0, v); self.fpu.last_op = "FSIN".into(); }
                        0xFF => { let v = self.fpu_st(0).cos(); self.fpu_set_st(0, v); self.fpu.last_op = "FCOS".into(); }
                        _ => { self.fpu.last_op = format!("D9 {:02X}", modrm); }
                    }
                }
            }
            0xDA => {
                if !is_reg {
                    let rhs = self.read_mem_i32(m.seg, m.off) as f64;
                    let st0 = self.fpu_st(0);
                    match m.reg {
                        0 => { self.fpu_set_st(0, st0 + rhs); self.fpu.last_op = "FIADD m32".into(); }
                        1 => { self.fpu_set_st(0, st0 * rhs); self.fpu.last_op = "FIMUL m32".into(); }
                        2 => { self.fpu_compare(st0, rhs); self.fpu.last_op = "FICOM m32".into(); }
                        3 => { self.fpu_compare(st0, rhs); self.fpu_pop(); self.fpu.last_op = "FICOMP m32".into(); }
                        4 => { self.fpu_set_st(0, st0 - rhs); self.fpu.last_op = "FISUB m32".into(); }
                        5 => { self.fpu_set_st(0, rhs - st0); self.fpu.last_op = "FISUBR m32".into(); }
                        6 => { self.fpu_set_st(0, st0 / rhs); self.fpu.last_op = "FIDIV m32".into(); }
                        7 => { self.fpu_set_st(0, rhs / st0); self.fpu.last_op = "FIDIVR m32".into(); }
                        _ => {}
                    }
                }
            }
            0xDB => {
                if is_reg && modrm == 0xE3 {
                    self.fpu = FpuState::default();
                    self.fpu.last_op = "FINIT".into();
                } else if !is_reg {
                    match m.reg {
                        0 => { let v = self.read_mem_i32(m.seg, m.off) as f64; self.fpu_push(v); self.fpu.last_op = "FILD m32".into(); }
                        2 => { let v = self.fpu_st(0).round() as i32; self.write_mem_i32(m.seg, m.off, v); self.fpu.last_op = "FIST m32".into(); }
                        3 => { let v = self.fpu_pop().round() as i32; self.write_mem_i32(m.seg, m.off, v); self.fpu.last_op = "FISTP m32".into(); }
                        _ => { self.fpu.last_op = format!("ESC DB /{}", m.reg); }
                    }
                }
            }
            0xDC => {
                if !is_reg {
                    let rhs = self.read_mem_f64(m.seg, m.off);
                    let st0 = self.fpu_st(0);
                    match m.reg {
                        0 => { self.fpu_set_st(0, st0 + rhs); self.fpu.last_op = "FADD m64".into(); }
                        1 => { self.fpu_set_st(0, st0 * rhs); self.fpu.last_op = "FMUL m64".into(); }
                        2 => { self.fpu_compare(st0, rhs); self.fpu.last_op = "FCOM m64".into(); }
                        3 => { self.fpu_compare(st0, rhs); self.fpu_pop(); self.fpu.last_op = "FCOMP m64".into(); }
                        4 => { self.fpu_set_st(0, st0 - rhs); self.fpu.last_op = "FSUB m64".into(); }
                        5 => { self.fpu_set_st(0, rhs - st0); self.fpu.last_op = "FSUBR m64".into(); }
                        6 => { self.fpu_set_st(0, st0 / rhs); self.fpu.last_op = "FDIV m64".into(); }
                        7 => { self.fpu_set_st(0, rhs / st0); self.fpu.last_op = "FDIVR m64".into(); }
                        _ => {}
                    }
                } else {
                    let st0 = self.fpu_st(0);
                    let sti = self.fpu_st(i);
                    match m.reg {
                        0 => { self.fpu_set_st(i, sti + st0); self.fpu.last_op = format!("FADD ST({i}), ST(0)"); }
                        1 => { self.fpu_set_st(i, sti * st0); self.fpu.last_op = format!("FMUL ST({i}), ST(0)"); }
                        4 => { self.fpu_set_st(i, st0 - sti); self.fpu.last_op = format!("FSUBR ST({i}), ST(0)"); }
                        5 => { self.fpu_set_st(i, sti - st0); self.fpu.last_op = format!("FSUB ST({i}), ST(0)"); }
                        6 => { self.fpu_set_st(i, st0 / sti); self.fpu.last_op = format!("FDIVR ST({i}), ST(0)"); }
                        7 => { self.fpu_set_st(i, sti / st0); self.fpu.last_op = format!("FDIV ST({i}), ST(0)"); }
                        _ => {}
                    }
                }
            }
            0xDD => {
                if !is_reg {
                    match m.reg {
                        0 => { let v = self.read_mem_f64(m.seg, m.off); self.fpu_push(v); self.fpu.last_op = "FLD m64".into(); }
                        2 => { let v = self.fpu_st(0); self.write_mem_f64(m.seg, m.off, v); self.fpu.last_op = "FST m64".into(); }
                        3 => { let v = self.fpu_pop(); self.write_mem_f64(m.seg, m.off, v); self.fpu.last_op = "FSTP m64".into(); }
                        7 => { let sw = self.fpu.status_word; self.write_mem16(m.seg, m.off, sw); self.fpu.last_op = "FSTSW".into(); }
                        _ => {}
                    }
                } else {
                    match m.reg {
                        0 => {
                            let phys = (self.fpu.top + i) & 7;
                            self.fpu_set_tag(phys, 3);
                            self.fpu.last_op = format!("FFREE ST({i})");
                        }
                        2 => { let v = self.fpu_st(0); self.fpu_set_st(i, v); self.fpu.last_op = format!("FST ST({i})"); }
                        3 => { let v = self.fpu_st(0); self.fpu_set_st(i, v); self.fpu_pop(); self.fpu.last_op = format!("FSTP ST({i})"); }
                        4 => { let a = self.fpu_st(0); let b = self.fpu_st(i); self.fpu_compare(a, b); self.fpu.last_op = format!("FUCOM ST({i})"); }
                        5 => { let a = self.fpu_st(0); let b = self.fpu_st(i); self.fpu_compare(a, b); self.fpu_pop(); self.fpu.last_op = format!("FUCOMP ST({i})"); }
                        _ => {}
                    }
                }
            }
            0xDE => {
                if !is_reg {
                    let rhs = (self.read_mem16(m.seg, m.off) as i16) as f64;
                    let st0 = self.fpu_st(0);
                    match m.reg {
                        0 => { self.fpu_set_st(0, st0 + rhs); self.fpu.last_op = "FIADD m16".into(); }
                        1 => { self.fpu_set_st(0, st0 * rhs); self.fpu.last_op = "FIMUL m16".into(); }
                        2 => { self.fpu_compare(st0, rhs); self.fpu.last_op = "FICOM m16".into(); }
                        3 => { self.fpu_compare(st0, rhs); self.fpu_pop(); self.fpu.last_op = "FICOMP m16".into(); }
                        4 => { self.fpu_set_st(0, st0 - rhs); self.fpu.last_op = "FISUB m16".into(); }
                        5 => { self.fpu_set_st(0, rhs - st0); self.fpu.last_op = "FISUBR m16".into(); }
                        6 => { self.fpu_set_st(0, st0 / rhs); self.fpu.last_op = "FIDIV m16".into(); }
                        7 => { self.fpu_set_st(0, rhs / st0); self.fpu.last_op = "FIDIVR m16".into(); }
                        _ => {}
                    }
                } else {
                    let st0 = self.fpu_st(0);
                    let sti = self.fpu_st(i);
                    match m.reg {
                        0 => { self.fpu_set_st(i, sti + st0); self.fpu_pop(); self.fpu.last_op = format!("FADDP ST({i})"); }
                        1 => { self.fpu_set_st(i, sti * st0); self.fpu_pop(); self.fpu.last_op = format!("FMULP ST({i})"); }
                        3 if modrm == 0xD9 => {
                            let st1 = self.fpu_st(1);
                            self.fpu_compare(st0, st1);
                            self.fpu_pop();
                            self.fpu_pop();
                            self.fpu.last_op = "FCOMPP".into();
                        }
                        4 => { self.fpu_set_st(i, st0 - sti); self.fpu_pop(); self.fpu.last_op = format!("FSUBRP ST({i})"); }
                        5 => { self.fpu_set_st(i, sti - st0); self.fpu_pop(); self.fpu.last_op = format!("FSUBP ST({i})"); }
                        6 => { self.fpu_set_st(i, st0 / sti); self.fpu_pop(); self.fpu.last_op = format!("FDIVRP ST({i})"); }
                        7 => { self.fpu_set_st(i, sti / st0); self.fpu_pop(); self.fpu.last_op = format!("FDIVP ST({i})"); }
                        _ => {}
                    }
                }
            }
            0xDF => {
                if !is_reg {
                    match m.reg {
                        0 => { let v = (self.read_mem16(m.seg, m.off) as i16) as f64; self.fpu_push(v); self.fpu.last_op = "FILD m16".into(); }
                        2 => { let v = self.fpu_st(0).round() as i16; self.write_mem16(m.seg, m.off, v as u16); self.fpu.last_op = "FIST m16".into(); }
                        3 => { let v = self.fpu_pop().round() as i16; self.write_mem16(m.seg, m.off, v as u16); self.fpu.last_op = "FISTP m16".into(); }
                        _ => {}
                    }
                } else if modrm == 0xE0 {
                    self.regs.ax = self.fpu.status_word;
                    self.fpu.last_op = "FSTSW AX".into();
                }
            }
            _ => {}
        }
    }

    pub fn evaluate_condition(&self, expr: &str) -> Result<bool, String> {
        let mut parser = ConditionParser::new(self, expr);
        let val = parser.parse()?;
        Ok(val != 0)
    }
}

struct ConditionParser<'a> {
    cpu: &'a Cpu8086,
    src: &'a str,
    pos: usize,
}

impl<'a> ConditionParser<'a> {
    fn new(cpu: &'a Cpu8086, src: &'a str) -> Self {
        Self { cpu, src, pos: 0 }
    }

    fn parse(&mut self) -> Result<i64, String> {
        let v = self.parse_or()?;
        self.skip_ws();
        if self.pos < self.src.len() {
            return Err(format!("Unexpected token '{}'", &self.src[self.pos..]));
        }
        Ok(v)
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.src.as_bytes().get(self.pos) {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn match_tok(&mut self, tok: &str) -> bool {
        self.skip_ws();
        if self.rest().starts_with(tok) {
            self.pos += tok.len();
            true
        } else {
            false
        }
    }

    fn parse_or(&mut self) -> Result<i64, String> {
        let mut left = self.parse_and()?;
        while self.match_tok("||") {
            let right = self.parse_and()?;
            left = if left != 0 || right != 0 { 1 } else { 0 };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<i64, String> {
        let mut left = self.parse_bit_or()?;
        while self.match_tok("&&") {
            let right = self.parse_bit_or()?;
            left = if left != 0 && right != 0 { 1 } else { 0 };
        }
        Ok(left)
    }

    fn parse_bit_or(&mut self) -> Result<i64, String> {
        let mut left = self.parse_bit_xor()?;
        loop {
            self.skip_ws();
            if self.rest().starts_with('|') && !self.rest().starts_with("||") {
                self.pos += 1;
                left |= self.parse_bit_xor()?;
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_bit_xor(&mut self) -> Result<i64, String> {
        let mut left = self.parse_bit_and()?;
        while self.match_tok("^") {
            left ^= self.parse_bit_and()?;
        }
        Ok(left)
    }

    fn parse_bit_and(&mut self) -> Result<i64, String> {
        let mut left = self.parse_eq()?;
        loop {
            self.skip_ws();
            if self.rest().starts_with('&') && !self.rest().starts_with("&&") {
                self.pos += 1;
                left &= self.parse_eq()?;
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_eq(&mut self) -> Result<i64, String> {
        let mut left = self.parse_rel()?;
        loop {
            if self.match_tok("==") {
                let r = self.parse_rel()?;
                left = if left == r { 1 } else { 0 };
            } else if self.match_tok("!=") {
                let r = self.parse_rel()?;
                left = if left != r { 1 } else { 0 };
            } else {
                self.skip_ws();
                if self.rest().starts_with('=') && !self.rest().starts_with("==") {
                    self.pos += 1;
                    let r = self.parse_rel()?;
                    left = if left == r { 1 } else { 0 };
                } else {
                    break;
                }
            }
        }
        Ok(left)
    }

    fn parse_rel(&mut self) -> Result<i64, String> {
        let mut left = self.parse_shift()?;
        loop {
            if self.match_tok("<=") {
                let r = self.parse_shift()?;
                left = if left <= r { 1 } else { 0 };
            } else if self.match_tok(">=") {
                let r = self.parse_shift()?;
                left = if left >= r { 1 } else { 0 };
            } else {
                self.skip_ws();
                if self.rest().starts_with('<') && !self.rest().starts_with("<<") {
                    self.pos += 1;
                    let r = self.parse_shift()?;
                    left = if left < r { 1 } else { 0 };
                } else if self.rest().starts_with('>') && !self.rest().starts_with(">>") {
                    self.pos += 1;
                    let r = self.parse_shift()?;
                    left = if left > r { 1 } else { 0 };
                } else {
                    break;
                }
            }
        }
        Ok(left)
    }

    fn parse_shift(&mut self) -> Result<i64, String> {
        let mut left = self.parse_add()?;
        loop {
            if self.match_tok("<<") {
                let r = self.parse_add()?;
                left = left.wrapping_shl((r & 63) as u32);
            } else if self.match_tok(">>") {
                let r = self.parse_add()?;
                left = left.wrapping_shr((r & 63) as u32);
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<i64, String> {
        let mut left = self.parse_mul()?;
        loop {
            if self.match_tok("+") {
                left = left.wrapping_add(self.parse_mul()?);
            } else if self.match_tok("-") {
                left = left.wrapping_sub(self.parse_mul()?);
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<i64, String> {
        let mut left = self.parse_unary()?;
        loop {
            if self.match_tok("*") {
                left = left.wrapping_mul(self.parse_unary()?);
            } else if self.match_tok("/") {
                let d = self.parse_unary()?;
                left = if d == 0 { 0 } else { left.wrapping_div(d) };
            } else if self.match_tok("%") {
                let d = self.parse_unary()?;
                left = if d == 0 { 0 } else { left.wrapping_rem(d) };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<i64, String> {
        if self.match_tok("+") {
            return self.parse_unary();
        }
        if self.match_tok("-") {
            return Ok(self.parse_unary()?.wrapping_neg());
        }
        if self.match_tok("~") {
            return Ok(!self.parse_unary()?);
        }
        if self.match_tok("!") {
            return Ok(if self.parse_unary()? == 0 { 1 } else { 0 });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<i64, String> {
        self.skip_ws();
        if self.match_tok("(") {
            let v = self.parse_or()?;
            if !self.match_tok(")") {
                return Err("Expected )".to_string());
            }
            return Ok(v);
        }

        let bytes = self.src.as_bytes();
        if bytes.get(self.pos) == Some(&b'\'') {
            self.pos += 1;
            let ch = *bytes
                .get(self.pos)
                .ok_or_else(|| "Unterminated char literal".to_string())?;
            self.pos += 1;
            if bytes.get(self.pos) != Some(&b'\'') {
                return Err("Unterminated char literal".to_string());
            }
            self.pos += 1;
            return Ok(ch as i64);
        }

        if bytes.get(self.pos) == Some(&b'[') {
            return self.parse_mem_access(false);
        }

        // Identifier
        if let Some(&b) = bytes.get(self.pos) {
            if b.is_ascii_alphabetic() || b == b'_' {
                let start = self.pos;
                let mut end = start + 1;
                while let Some(&c) = bytes.get(end) {
                    if c.is_ascii_alphanumeric() || c == b'_' {
                        end += 1;
                    } else {
                        break;
                    }
                }
                let raw = &self.src[start..end];
                let upper = raw.to_ascii_uppercase();

                if matches!(upper.as_str(), "MEM" | "BYTE" | "WORD") && bytes.get(end) == Some(&b'[') {
                    self.pos = end;
                    return self.parse_mem_access(upper == "WORD");
                }

                if let Some(reg_val) = self.lookup_ident(&upper) {
                    self.pos = end;
                    return Ok(reg_val);
                }

                if let Some(hex_body) = raw.strip_suffix('h').or_else(|| raw.strip_suffix('H')) {
                    if !hex_body.is_empty() && hex_body.chars().all(|c| c.is_ascii_hexdigit()) {
                        if let Ok(v) = i64::from_str_radix(hex_body, 16) {
                            self.pos = end;
                            return Ok(v);
                        }
                    }
                }

                return Err(format!("Unknown identifier '{}'", raw));
            }
        }

        // Numeric literal: 0x..., $..., ...h, ...b, ...o/q, decimal
        let rest = self.rest();
        if let Some(hex_start) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
            let len = hex_start.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
            if len > 0 {
                let v = i64::from_str_radix(&hex_start[..len], 16).map_err(|e| e.to_string())?;
                self.pos += 2 + len;
                return Ok(v);
            }
        }
        if let Some(hex_start) = rest.strip_prefix('$') {
            let len = hex_start.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
            if len > 0 {
                let v = i64::from_str_radix(&hex_start[..len], 16).map_err(|e| e.to_string())?;
                self.pos += 1 + len;
                return Ok(v);
            }
        }
        if rest.as_bytes().first().map(|b| b.is_ascii_digit()).unwrap_or(false) {
            let len = rest.bytes().take_while(|b| b.is_ascii_alphanumeric()).count();
            let tok = &rest[..len];
            self.pos += len;
            if let Some(body) = tok.strip_suffix('h').or_else(|| tok.strip_suffix('H')) {
                return i64::from_str_radix(body, 16).map_err(|e| e.to_string());
            }
            if let Some(body) = tok.strip_suffix('b').or_else(|| tok.strip_suffix('B')) {
                return i64::from_str_radix(body, 2).map_err(|e| e.to_string());
            }
            if let Some(body) = tok
                .strip_suffix('o')
                .or_else(|| tok.strip_suffix('O'))
                .or_else(|| tok.strip_suffix('q'))
                .or_else(|| tok.strip_suffix('Q'))
            {
                return i64::from_str_radix(body, 8).map_err(|e| e.to_string());
            }
            return tok.parse::<i64>().map_err(|e| e.to_string());
        }

        Err(format!("Expected expression at '{}'", rest))
    }

    fn parse_mem_access(&mut self, is_word: bool) -> Result<i64, String> {
        if !self.match_tok("[") {
            return Err("Expected [".to_string());
        }
        if let Some(rel_close) = self.rest().find(']') {
            let inner = self.rest()[..rel_close].trim();
            let parts: Vec<&str> = inner.split(':').collect();
            if parts.len() == 2 {
                let s_tok = parts[0].trim();
                let o_tok = parts[1].trim();
                let is_pure_hex = |t: &str| -> bool {
                    let body = t.strip_suffix('h').or_else(|| t.strip_suffix('H')).unwrap_or(t);
                    !body.is_empty()
                        && body.chars().all(|c| c.is_ascii_hexdigit())
                        && self.lookup_ident(&t.to_ascii_uppercase()).is_none()
                };
                if is_pure_hex(s_tok) && is_pure_hex(o_tok) {
                    let s_body = s_tok.strip_suffix('h').or_else(|| s_tok.strip_suffix('H')).unwrap_or(s_tok);
                    let o_body = o_tok.strip_suffix('h').or_else(|| o_tok.strip_suffix('H')).unwrap_or(o_tok);
                    let seg = u16::from_str_radix(s_body, 16).unwrap_or(0);
                    let off = u16::from_str_radix(o_body, 16).unwrap_or(0);
                    self.pos += rel_close + 1;
                    return Ok(if is_word {
                        self.cpu.read_mem16(seg, off) as i64
                    } else {
                        self.cpu.read_mem8(seg, off) as i64
                    });
                }
            }
        }
        let first = self.parse_add()?;
        self.skip_ws();
        if self.match_tok(":") {
            let off = self.parse_add()?;
            if !self.match_tok("]") {
                return Err("Expected ]".to_string());
            }
            let s16 = (first & 0xFFFF) as u16;
            let o16 = (off & 0xFFFF) as u16;
            return Ok(if is_word {
                self.cpu.read_mem16(s16, o16) as i64
            } else {
                self.cpu.read_mem8(s16, o16) as i64
            });
        }
        if !self.match_tok("]") {
            return Err("Expected ]".to_string());
        }
        let addr = (first as u32) as usize;
        Ok(if is_word {
            self.cpu.read_phys16(addr) as i64
        } else {
            self.cpu.read_phys8(addr) as i64
        })
    }

    fn lookup_ident(&self, upper: &str) -> Option<i64> {
        let r = &self.cpu.regs;
        let v: u16 = match upper {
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
            "FLAGS" => r.flags,
            "AL" => r.ax & 0xFF,
            "AH" => (r.ax >> 8) & 0xFF,
            "BL" => r.bx & 0xFF,
            "BH" => (r.bx >> 8) & 0xFF,
            "CL" => r.cx & 0xFF,
            "CH" => (r.cx >> 8) & 0xFF,
            "DL" => r.dx & 0xFF,
            "DH" => (r.dx >> 8) & 0xFF,
            "CF" => u16::from((r.flags & flag_masks::CF) != 0),
            "PF" => u16::from((r.flags & flag_masks::PF) != 0),
            "AF" => u16::from((r.flags & flag_masks::AF) != 0),
            "ZF" => u16::from((r.flags & flag_masks::ZF) != 0),
            "SF" => u16::from((r.flags & flag_masks::SF) != 0),
            "TF" => u16::from((r.flags & flag_masks::TF) != 0),
            "IF" => u16::from((r.flags & flag_masks::IF) != 0),
            "DF" => u16::from((r.flags & flag_masks::DF) != 0),
            "OF" => u16::from((r.flags & flag_masks::OF) != 0),
            _ => return None,
        };
        Some(v as i64)
    }
}

/// Lexical Flag Analyzer helper for the Win95 `frmFlagAnalyzer` window.
/// Returns `(mnemonic, condition_text, would_jump)` for all 17 8086 conditional jumps.
pub fn evaluate_branch_conditions(flags: u16, cx: u16) -> Vec<(&'static str, &'static str, bool)> {
    let cf = (flags & flag_masks::CF) != 0;
    let pf = (flags & flag_masks::PF) != 0;
    let zf = (flags & flag_masks::ZF) != 0;
    let sf = (flags & flag_masks::SF) != 0;
    let of = (flags & flag_masks::OF) != 0;

    vec![
        ("JE / JZ", "ZF = 1", zf),
        ("JNE / JNZ", "ZF = 0", !zf),
        ("JA / JNBE", "CF = 0 AND ZF = 0", !cf && !zf),
        ("JAE / JNB / JNC", "CF = 0", !cf),
        ("JB / JNAE / JC", "CF = 1", cf),
        ("JBE / JNA", "CF = 1 OR ZF = 1", cf || zf),
        ("JG / JNLE", "ZF = 0 AND SF = OF", !zf && (sf == of)),
        ("JGE / JNL", "SF = OF", sf == of),
        ("JL / JNGE", "SF != OF", sf != of),
        ("JLE / JNG", "ZF = 1 OR SF != OF", zf || (sf != of)),
        ("JO", "OF = 1", of),
        ("JNO", "OF = 0", !of),
        ("JS", "SF = 1", sf),
        ("JNS", "SF = 0", !sf),
        ("JP / JPE", "PF = 1", pf),
        ("JNP / JPO", "PF = 0", !pf),
        ("JCXZ", "CX = 0", cx == 0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::debug_cli::execute_debug_command;
    use crate::devices::{DeviceManager, VirtualDeviceId};

    fn make_com(code: &[u8]) -> AssemblerResult {
        AssemblerResult {
            ok: true,
            format: OutputFormat::Com,
            binary: code.to_vec(),
            code_image: code.to_vec(),
            load_segment: 0x0100,
            load_offset: 0x0100,
            initial_registers: RegisterState {
                cs: 0x0100,
                ds: 0x0100,
                es: 0x0100,
                ss: 0x0100,
                ip: 0x0100,
                sp: 0xFFFE,
                ..RegisterState::default()
            },
            relocations: Vec::new(),
            binf: None,
            symbols: Vec::new(),
            listing: Vec::new(),
            line_to_addr: HashMap::new(),
            addr_to_line: HashMap::new(),
            start_devices: Vec::new(),
            errors: Vec::new(),
            listing_text: String::new(),
            symbol_text: String::new(),
        }
    }

    #[test]
    fn test_cpu_alu_step_back_and_debug_cli() {
        // MOV AX, 1234h ; ADD AX, 0006h ; HLT
        let prog = make_com(&[0xB8, 0x34, 0x12, 0x05, 0x06, 0x00, 0xF4]);
        let mut cpu = Cpu8086::new();
        cpu.load_program(&prog);

        let ins = disassemble_one(&cpu.ram, 0x0100, 0x0100);
        assert_eq!(ins.text, "mov ax, 1234h");
        let ins2 = disassemble_one(&cpu.ram, 0x0100, 0x0103);
        assert_eq!(ins2.text, "add ax, 0006h");

        cpu.step();
        assert_eq!(cpu.regs.ax, 0x1234);
        cpu.step();
        assert_eq!(cpu.regs.ax, 0x123A);
        assert!(cpu.step_back());
        assert_eq!(cpu.regs.ax, 0x1234);

        let r_out = execute_debug_command(&mut cpu, "r");
        assert!(r_out.contains("AX=1234"));
        let res = cpu.run_batch(100);
        assert_eq!(res.status, CpuStatus::Halted);
        assert_eq!(cpu.regs.ax, 0x123A);
    }

    #[test]
    fn test_bios_int10_vga_and_int21_stdout() {
        // MOV AH, 0Eh ; MOV AL, 'A' ; INT 10h ; INT 20h
        let prog = make_com(&[0xB4, 0x0E, 0xB0, b'A', 0xCD, 0x10, 0xCD, 0x20]);
        let mut cpu = Cpu8086::new();
        cpu.load_program(&prog);
        let res = cpu.run_batch(100);
        assert_eq!(res.status, CpuStatus::Halted);
        assert_eq!(cpu.screen.stdout_log, "A");
        assert_eq!(cpu.ram[0xB8000], b'A');
        assert_eq!(cpu.ram[0x0450], 1); // cursor col in BDA
    }

    #[test]
    fn test_devices_and_port_bus() {
        let mut bus = PortBus::new();
        let mut dm = DeviceManager::new();
        dm.activate(VirtualDeviceId::LedDisplay, &mut bus);
        dm.activate(VirtualDeviceId::StepperMotor, &mut bus);
        dm.activate(VirtualDeviceId::Thermometer, &mut bus);
        dm.activate(VirtualDeviceId::Robot, &mut bus);
        dm.activate(VirtualDeviceId::Printer, &mut bus);
        dm.activate(VirtualDeviceId::VgaState, &mut bus);

        // LED signed -123
        bus.write_word(199, (-123i16) as u16);
        // Stepper motor coil 001b -> rotor moves +2
        assert_eq!(bus.read_byte(7) & 0x80, 0x80);
        bus.write_byte(7, 0x01);
        // Printer 'X'
        bus.write_byte(130, b'X');
        // Robot examine front (cmd 4)
        bus.write_byte(9, 4);

        dm.tick_all_once(&mut bus);

        assert_eq!(dm.led_display.value, -123);
        assert_eq!(dm.led_display.digits, [0, 0, 1, 2, 3]);
        assert_eq!(dm.stepper_motor.rotor_state, 1);
        assert_eq!(dm.stepper_motor.dot_pos, 2);
        assert_eq!(bus.read_byte(7), 0x81);
        assert_eq!(dm.printer.text(), "X");
        assert_eq!(bus.read_byte(130), 0);
        assert!(dm.robot.has_data_ready());
        assert_eq!(bus.read_byte(10), 0); // cell (3,1) is EMPTY
        assert_eq!(dm.vga_state.value, 255);
    }

    #[test]
    fn test_live_alu_fpu_and_branch_analyzer() {
        let mut cpu = Cpu8086::new();
        // Program:
        //   0100: B8 05 00    MOV AX, 0005h
        //   0103: 05 FB FF    ADD AX, FFFBh  (AX = 0000h, ZF=1, CF=1, PF=1)
        //   0106: DB E3       FINIT
        //   0108: D9 E8       FLD1           (ST0 = 1.0)
        //   010A: D9 EB       FLDPI          (ST0 = PI, ST1 = 1.0)
        //   010C: D8 C1       FADD ST(0), ST(1) (ST0 = PI + 1.0)
        //   010E: D9 E0       FCHS           (ST0 = -(PI + 1.0))
        //   0110: D9 E1       FABS           (ST0 = PI + 1.0)
        //   0112: 9B          FWAIT
        //   0113: F4          HLT
        let code: [u8; 20] = [
            0xB8, 0x05, 0x00,
            0x05, 0xFB, 0xFF,
            0xDB, 0xE3,
            0xD9, 0xE8,
            0xD9, 0xEB,
            0xD8, 0xC1,
            0xD9, 0xE0,
            0xD9, 0xE1,
            0x9B,
            0xF4,
        ];
        let base = phys_addr(cpu.regs.cs, cpu.regs.ip);
        for (i, &b) in code.iter().enumerate() {
            cpu.ram[base + i] = b;
        }

        cpu.step(); // MOV AX, 5
        cpu.step(); // ADD AX, FFFBh
        assert_eq!(cpu.regs.ax, 0);
        assert_eq!(cpu.last_alu_op.mnemonic, "ADD");
        assert_eq!(cpu.last_alu_op.op_a_val, 0x0005);
        assert_eq!(cpu.last_alu_op.op_b_val, 0xFFFB);
        assert_eq!(cpu.last_alu_op.result_val, 0x0000);
        assert!(cpu.last_alu_op.is_word);
        assert_ne!(cpu.last_alu_op.flags_after & flag_masks::ZF, 0);
        assert_ne!(cpu.last_alu_op.flags_after & flag_masks::CF, 0);

        // Verify Flag Analyzer on ZF=1, CF=1, CX=0
        let branches = evaluate_branch_conditions(cpu.regs.flags, 0);
        assert_eq!(branches.len(), 17);
        assert!(branches.iter().find(|b| b.0 == "JE / JZ").unwrap().2);
        assert!(!branches.iter().find(|b| b.0 == "JNE / JNZ").unwrap().2);
        assert!(branches.iter().find(|b| b.0 == "JB / JNAE / JC").unwrap().2);
        assert!(branches.iter().find(|b| b.0 == "JCXZ").unwrap().2);

        // Run remaining FPU instructions until HLT
        for _ in 0..50 {
            if cpu.status == CpuStatus::Halted {
                break;
            }
            cpu.step();
        }
        assert_eq!(cpu.status, CpuStatus::Halted);
        let st0 = cpu.fpu.st[cpu.fpu.top as usize];
        assert!((st0 - (std::f64::consts::PI + 1.0)).abs() < 1e-9);
        assert_eq!(cpu.fpu.last_op, "FWAIT");
    }

    #[test]
    fn test_port_bus_sync_io_files() {
        let mut bus = PortBus::new();
        bus.write_word(199, 42);
        let dir = std::env::temp_dir();
        let io_path = dir.join("emu8086_test_sync.io");
        let hw_path = dir.join("emu8086_test_sync.hw");
        let _ = std::fs::remove_file(&io_path);
        let _ = std::fs::remove_file(&hw_path);

        // External tool triggers HW IRQ 0x1C in hw_path
        let mut ext_hw = vec![0u8; 256];
        ext_hw[0x1C] = 0xFF;
        std::fs::write(&hw_path, &ext_hw).unwrap();

        bus.sync_io_files(Some(&io_path), Some(&hw_path)).unwrap();
        assert_eq!(bus.hw_interrupts[0x1C], 0xFF);
        let io_bytes = std::fs::read(&io_path).unwrap();
        assert_eq!(io_bytes.len(), 65536);
        assert_eq!(io_bytes[199], 42);

        let _ = std::fs::remove_file(&io_path);
        let _ = std::fs::remove_file(&hw_path);
    }

    #[test]
    fn test_max_undo_frames_2000() {
        assert_eq!(MAX_UNDO_FRAMES, 2000);
        let mut cpu = Cpu8086::new();
        let base = phys_addr(cpu.regs.cs, cpu.regs.ip);
        // 600 NOPs followed by HLT
        for i in 0..600 {
            cpu.ram[base + i] = 0x90;
        }
        cpu.ram[base + 600] = 0xF4;
        for _ in 0..600 {
            cpu.step();
        }
        assert_eq!(cpu.undo_history.len(), 600);
        assert!(cpu.step_back());
        assert_eq!(cpu.undo_history.len(), 599);
    }

    #[test]
    fn follows_the_real_8086_where_later_cpus_differ() {
        let run = |code: &[u8], set: &dyn Fn(&mut Cpu8086)| {
            let mut cpu = Cpu8086::new();
            cpu.load_program(&make_com(code));
            set(&mut cpu);
            cpu.step();
            cpu
        };

        // FFFF:0010 is physical 0: there is no A20 line.
        assert_eq!(phys_addr(0xFFFF, 0x0010), 0);

        // PUSH SP stores the decremented SP in both encodings.
        for code in [&[0x54u8][..], &[0xFF, 0xF4][..]] {
            let cpu = run(code, &|_| {});
            assert_eq!(cpu.read_mem16(cpu.regs.ss, cpu.regs.sp), cpu.regs.sp);
        }

        // SHL AX, CL with CL = 33 clears AX; the 80186 form C1 /4 masks the count to 1.
        let cpu = run(&[0xD3, 0xE0], &|c| { c.regs.ax = 1; c.regs.cx = 33; });
        assert_eq!(cpu.regs.ax, 0);
        let cpu = run(&[0xC1, 0xE0, 33], &|c| c.regs.ax = 1);
        assert_eq!(cpu.regs.ax, 2);

        // DAA with AL = 9Eh and AF = 1 only adds 6.
        let cpu = run(&[0x27], &|c| {
            c.regs.ax = 0x9E;
            c.set_flag(flag_masks::AF, true);
            c.set_flag(flag_masks::CF, false);
        });
        assert_eq!(cpu.regs.ax, 0xA4);
        assert!(!cpu.get_flag(flag_masks::CF));

        // IDIV BL: -127 fits, -128 raises INT 0 and the saved IP is the next instruction.
        let cpu = run(&[0xF6, 0xFB], &|c| { c.regs.ax = (-127i16) as u16; c.regs.bx = 1; });
        assert_eq!(cpu.regs.ax, 0x0081);
        let cpu = run(&[0xF6, 0xFB], &|c| {
            c.regs.ax = (-128i16) as u16;
            c.regs.bx = 1;
            c.ram[..4].copy_from_slice(&[0x00, 0x00, 0x00, 0x20]); // own INT 0 handler
        });
        assert_eq!(cpu.regs.ax, 0xFF80);
        assert_eq!((cpu.regs.cs, cpu.regs.ip), (0x2000, 0x0000));
        assert_eq!(cpu.read_mem16(cpu.regs.ss, cpu.regs.sp), 0x0102);
    }

    #[test]
    fn opens_snapshots_saved_with_the_old_ram_size() {
        let mut cpu = Cpu8086::new();
        cpu.ram[0x12345] = 0x5A;
        let mut snap = cpu.to_snapshot();
        snap.ram_rle.push(((OLD_SNAPSHOT_RAM_SIZE - RAM_SIZE) as u32, 0));
        let mut cpu2 = Cpu8086::new();
        cpu2.from_snapshot(&snap).unwrap();
        assert_eq!(cpu2.ram.len(), RAM_SIZE);
        assert_eq!(cpu2.ram[0x12345], 0x5A);
    }

    #[test]
    fn test_watchpoints_trigger_and_stop_batch() {
        let mut cpu = Cpu8086::new();
        let target_phys = phys_addr(cpu.regs.ds, 0x0500);
        cpu.watchpoints.insert(target_phys);
        let base = phys_addr(cpu.regs.cs, cpu.regs.ip);
        // NOP; MOV BYTE PTR [0500h], 42h; NOP; HLT
        let code: [u8; 8] = [0x90, 0xC6, 0x06, 0x00, 0x05, 0x42, 0x90, 0xF4];
        for (i, &b) in code.iter().enumerate() {
            cpu.ram[base + i] = b;
        }
        let res = cpu.run_batch(10);
        assert_eq!(res.watchpoint_hit, Some(target_phys));
        assert_eq!(res.status, CpuStatus::Paused);
        assert_eq!(cpu.ram[target_phys], 0x42);
    }

    #[test]
    fn test_last_step_ports_tracking() {
        let mut cpu = Cpu8086::new();
        let base = phys_addr(cpu.regs.cs, cpu.regs.ip);
        // OUT 0x10, AL; IN AL, 0x20; NOP
        let code: [u8; 5] = [0xE6, 0x10, 0xE4, 0x20, 0x90];
        for (i, &b) in code.iter().enumerate() {
            cpu.ram[base + i] = b;
        }
        cpu.step();
        assert_eq!(cpu.last_step_ports, vec![0x10]);
        cpu.step();
        assert_eq!(cpu.last_step_ports, vec![0x20]);
        cpu.step();
        assert!(cpu.last_step_ports.is_empty());
    }

    #[test]
    fn test_smart_stepping_rep_run_to_phys_and_next_int() {
        let mut cpu = Cpu8086::new();
        let base = phys_addr(cpu.regs.cs, cpu.regs.ip);
        cpu.regs.cx = 3;
        cpu.regs.di = 0x0400;
        cpu.regs.ax = 0x00AA;
        // REP STOSB (F3 AA); NOP (90); INT 21h (CD 21)
        let code: [u8; 5] = [0xF3, 0xAA, 0x90, 0xCD, 0x21];
        for (i, &b) in code.iter().enumerate() {
            cpu.ram[base + i] = b;
        }
        cpu.step_over();
        assert_eq!(cpu.regs.cx, 0);
        assert_eq!(cpu.regs.ip, 0x0102);

        // run_to_phys to 0x0103 (INT 21h)
        let target = phys_addr(cpu.regs.cs, 0x0103);
        let r1 = cpu.run_to_phys(target, 10);
        assert_eq!(r1.status, CpuStatus::Paused);
        assert_eq!(cpu.regs.ip, 0x0103);

        // Reset and test run_to_next_int
        cpu.reset();
        let base2 = phys_addr(cpu.regs.cs, cpu.regs.ip);
        let code2: [u8; 4] = [0x90, 0x90, 0xCD, 0x21];
        for (i, &b) in code2.iter().enumerate() {
            cpu.ram[base2 + i] = b;
        }
        let r2 = cpu.run_to_next_int(10);
        assert_eq!(r2.status, CpuStatus::Paused);
        assert_eq!(cpu.regs.ip, 0x0102);
    }

    #[test]
    fn test_preview_effective_address() {
        let mut cpu = Cpu8086::new();
        cpu.regs.bx = 0x0200;
        cpu.regs.si = 0x0010;
        let phys = phys_addr(cpu.regs.ds, 0x0214);
        cpu.ram[phys] = 0x78;
        cpu.ram[phys + 1] = 0x56;
        let base = phys_addr(cpu.regs.cs, cpu.regs.ip);
        // MOV AX, [BX+SI+4] -> 8B 40 04
        cpu.ram[base] = 0x8B;
        cpu.ram[base + 1] = 0x40;
        cpu.ram[base + 2] = 0x04;

        let preview = cpu.preview_effective_address().expect("should preview EA");
        assert_eq!(preview.seg, cpu.regs.ds);
        assert_eq!(preview.off, 0x0214);
        assert_eq!(preview.phys, phys);
        assert_eq!(preview.byte_val, 0x78);
        assert_eq!(preview.word_val, 0x5678);
    }

    #[test]
    fn test_stack_annotations_lifecycle() {
        let mut cpu = Cpu8086::new();
        let base = phys_addr(cpu.regs.cs, cpu.regs.ip);
        // PUSH AX (50); CALL +2 (E8 02 00); POP AX (58); HLT (F4); RET (C3)
        let code: [u8; 7] = [0x50, 0xE8, 0x02, 0x00, 0x58, 0xF4, 0xC3];
        for (i, &b) in code.iter().enumerate() {
            cpu.ram[base + i] = b;
        }
        cpu.step(); // PUSH AX
        let sp_push = cpu.regs.sp;
        assert_eq!(cpu.stack_annotations.get(&sp_push).unwrap().tag, StackTag::Push);

        cpu.step(); // CALL
        let sp_call = cpu.regs.sp;
        assert_eq!(
            cpu.stack_annotations.get(&sp_call).unwrap().tag,
            StackTag::CallReturn
        );

        cpu.step(); // RET
        assert!(!cpu.stack_annotations.contains_key(&sp_call));
        assert!(cpu.stack_annotations.contains_key(&sp_push));

        cpu.step(); // POP AX
        assert!(cpu.stack_annotations.is_empty());

        cpu.reset();
        assert!(cpu.stack_annotations.is_empty());
    }

    #[test]
    fn test_snapshot_roundtrip_cli_args_and_floppy_boot() {
        let mut cpu = Cpu8086::new();
        let res = crate::assembler::assemble("org 100h\nmov ax, 1234h\nret\n");
        assert!(res.ok);
        cpu.load_program(&res);
        cpu.set_command_line_args("/v test");
        assert_eq!(cpu.read_phys8(phys_addr(cpu.regs.cs, 0x0080)), 8);
        assert_eq!(cpu.read_phys8(phys_addr(cpu.regs.cs, 0x0081)), b' ');
        assert_eq!(cpu.read_phys8(phys_addr(cpu.regs.cs, 0x0089)), 0x0D);

        cpu.step();
        let snap = cpu.to_snapshot();
        let json = serde_json::to_string(&snap).unwrap();
        let parsed: CpuSnapshot = serde_json::from_str(&json).unwrap();
        let mut cpu2 = Cpu8086::new();
        cpu2.from_snapshot(&parsed).unwrap();
        assert_eq!(cpu2.regs.ax, 0x1234);
        assert_eq!(cpu2.step_count, 1);

        let boot_bytes = [0xB8u8, 0x41, 0x0E, 0xCD, 0x10, 0xF4];
        assert_eq!(cpu2.floppy.write_bin_chs(0, 0, 1, &boot_bytes).unwrap(), 1);
        cpu2.boot_from_floppy();
        assert_eq!(cpu2.regs.cs, 0x0000);
        assert_eq!(cpu2.regs.ip, 0x7C00);
        assert_eq!(cpu2.read_phys8(phys_addr(0x0000, 0x7C00)), 0xB8);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuSnapshot {
    pub magic: String,
    pub regs: RegisterState,
    pub prev_regs: RegisterState,
    pub ram_rle: Vec<(u32, u8)>,
    pub floppy_rle: Vec<(u32, u8)>,
    pub vdrive: VDriveSnapshot,
    pub status: CpuStatus,
    pub error_message: Option<String>,
    pub exit_code: u8,
    pub step_count: u64,
    pub breakpoints: Vec<usize>,
    pub watchpoints: Vec<usize>,
    pub stack_annotations: Vec<(u16, StackAnnotation)>,
    pub stop_condition: StopCondition,
    pub dta_segment: u16,
    pub dta_offset: u16,
    pub dos_mem_blocks: Vec<(u16, u16)>,
    pub screen: ScreenState,
    pub mouse: MouseState,
    pub fpu: FpuState,
    pub last_alu_op: AluLastOp,
    pub last_loaded_program: Option<AssemblerResult>,
}

fn rle_encode(data: &[u8]) -> Vec<(u32, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        let mut run = 1u32;
        while i + (run as usize) < data.len() && data[i + (run as usize)] == b {
            run += 1;
        }
        out.push((run, b));
        i += run as usize;
    }
    out
}

fn rle_decode(runs: &[(u32, u8)], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(expected_len);
    for &(cnt, b) in runs {
        if out.len() + (cnt as usize) > expected_len {
            return Err("RLE snapshot overflows buffer".into());
        }
        out.resize(out.len() + (cnt as usize), b);
    }
    if out.len() != expected_len {
        return Err(format!(
            "RLE snapshot length mismatch: got {}, expected {}",
            out.len(),
            expected_len
        ));
    }
    Ok(out)
}
