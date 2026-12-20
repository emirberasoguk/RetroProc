use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Com,
    Exe,
    Bin,
    Boot,
}

impl OutputFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            OutputFormat::Com => "com",
            OutputFormat::Exe => "exe",
            OutputFormat::Bin => "bin",
            OutputFormat::Boot => "boot",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterState {
    pub ax: u16,
    pub bx: u16,
    pub cx: u16,
    pub dx: u16,
    pub sp: u16,
    pub bp: u16,
    pub si: u16,
    pub di: u16,
    pub cs: u16,
    pub ds: u16,
    pub es: u16,
    pub ss: u16,
    pub ip: u16,
    pub flags: u16,
}

impl Default for RegisterState {
    fn default() -> Self {
        Self {
            ax: 0,
            bx: 0,
            cx: 0,
            dx: 0,
            sp: 0xFFFE,
            bp: 0,
            si: 0,
            di: 0,
            cs: 0x0700,
            ds: 0x0700,
            es: 0x0700,
            ss: 0x0700,
            ip: 0x0100,
            flags: 0x0202,
        }
    }
}

pub mod flag_masks {
    pub const CF: u16 = 0x0001;
    pub const PF: u16 = 0x0004;
    pub const AF: u16 = 0x0010;
    pub const ZF: u16 = 0x0040;
    pub const SF: u16 = 0x0080;
    pub const TF: u16 = 0x0100;
    pub const IF: u16 = 0x0200;
    pub const DF: u16 = 0x0400;
    pub const OF: u16 = 0x0800;
    pub const BASE_8086: u16 = 0x0002;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VarFormatHint {
    #[default]
    Default,
    Ascii,
    String,
    Hex,
    Signed,
    Bin,
    Unsigned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolEntry {
    pub name: String,
    pub segment: u16,
    pub segment_name: String,
    pub offset: u16,
    pub phys_addr: u32,
    pub size: u8,
    pub elements: usize,
    pub kind: String, // "var" | "label" | "proc" | "equ" | "segment"
    pub value: Option<i64>,
    pub line: usize,
    #[serde(default)]
    pub format_hint: VarFormatHint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingEntry {
    pub line: usize,
    pub segment: u16,
    pub offset: u16,
    pub phys_addr: u32,
    pub bytes: Vec<u8>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemPatch {
    pub phys_addr: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinfConfig {
    pub load_segment: u16,
    pub load_offset: u16,
    pub registers: RegisterState,
    pub mem_patches: Vec<MemPatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssemblerError {
    pub line: usize,
    pub column: Option<usize>,
    pub message: String,
    pub severity: String, // "error" | "warning"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExeRelocation {
    pub offset: u16,
    pub segment: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssemblerResult {
    pub ok: bool,
    pub format: OutputFormat,
    pub binary: Vec<u8>,
    pub code_image: Vec<u8>,
    pub load_segment: u16,
    pub load_offset: u16,
    pub initial_registers: RegisterState,
    pub relocations: Vec<ExeRelocation>,
    pub binf: Option<BinfConfig>,
    pub symbols: Vec<SymbolEntry>,
    pub listing: Vec<ListingEntry>,
    pub line_to_addr: HashMap<usize, u32>,
    pub addr_to_line: HashMap<u32, usize>,
    pub start_devices: Vec<String>,
    pub errors: Vec<AssemblerError>,
    pub listing_text: String,
    pub symbol_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodedInstruction {
    pub phys_addr: u32,
    pub segment: u16,
    pub offset: u16,
    pub length: usize,
    pub bytes: Vec<u8>,
    pub mnemonic: String,
    pub operands: String,
    pub text: String,
    pub is_call: bool,
    pub is_int: bool,
    pub is_hlt: bool,
    pub is_ret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuStatus {
    Ready,
    Running,
    Paused,
    WaitingKey,
    Halted,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CursorPos {
    pub row: u8,
    pub col: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenState {
    pub mode: u8,
    pub cols: u16,
    pub rows: u16,
    pub active_page: u8,
    pub cursor_visible: bool,
    pub cursor_start: u8,
    pub cursor_end: u8,
    pub cursors: Vec<CursorPos>,
    pub text_version: u64,
    pub vga_version: u64,
    pub stdout_log: String,
}

impl Default for ScreenState {
    fn default() -> Self {
        Self {
            mode: 0x03,
            cols: 80,
            rows: 25,
            active_page: 0,
            cursor_visible: true,
            cursor_start: 6,
            cursor_end: 7,
            cursors: vec![CursorPos { row: 0, col: 0 }; 8],
            text_version: 0,
            vga_version: 0,
            stdout_log: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct MouseState {
    pub installed: bool,
    pub visible: bool,
    pub x: u16,
    pub y: u16,
    pub buttons: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct KeyEvent8086 {
    pub ascii: u8,
    pub scancode: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AluLastOp {
    pub mnemonic: String,
    pub op_a_name: String,
    pub op_a_val: u16,
    pub op_b_name: String,
    pub op_b_val: u16,
    pub result_val: u16,
    pub is_word: bool,
    pub flags_before: u16,
    pub flags_after: u16,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FpuState {
    pub st: [f64; 8],
    pub top: u8,
    pub control_word: u16,
    pub status_word: u16,
    pub tag_word: u16,
    pub last_op: String,
}

impl Default for FpuState {
    fn default() -> Self {
        Self {
            st: [0.0; 8],
            top: 0,
            control_word: 0x037F,
            status_word: 0x0000,
            tag_word: 0xFFFF,
            last_op: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepResult {
    pub executed: Option<DecodedInstruction>,
    pub status: CpuStatus,
    pub changed_regs: Vec<String>,
    pub error: Option<String>,
    pub stop_condition_matched: Option<String>,
    pub watchpoint_hit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveAddrPreview {
    pub seg: u16,
    pub off: u16,
    pub phys: usize,
    pub byte_val: u8,
    pub word_val: u16,
    pub expr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StackTag {
    Push,
    CallReturn,
    IntReturn,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StackAnnotation {
    pub sp: u16,
    pub tag: StackTag,
    pub label: String,
}

#[inline]
pub fn phys_addr(seg: u16, off: u16) -> usize {
    (((seg as usize) << 4) + (off as usize)) & 0xF_FFFF
}

#[inline]
pub fn hex2(n: u8) -> String {
    format!("{:02X}", n)
}

#[inline]
pub fn hex4(n: u16) -> String {
    format!("{:04X}", n)
}
