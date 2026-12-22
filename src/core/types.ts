export type OutputFormat = 'com' | 'exe' | 'bin' | 'boot';

export interface RegisterState {
  ax: number;
  bx: number;
  cx: number;
  dx: number;
  sp: number;
  bp: number;
  si: number;
  di: number;
  cs: number;
  ds: number;
  es: number;
  ss: number;
  ip: number;
  flags: number;
}

export interface FlagBits {
  cf: boolean; // bit 0 (0x0001)
  pf: boolean; // bit 2 (0x0004)
  af: boolean; // bit 4 (0x0010)
  zf: boolean; // bit 6 (0x0040)
  sf: boolean; // bit 7 (0x0080)
  tf: boolean; // bit 8 (0x0100)
  if: boolean; // bit 9 (0x0200)
  df: boolean; // bit 10 (0x0400)
  of: boolean; // bit 11 (0x0800)
}

export const FLAG_MASKS = {
  CF: 0x0001,
  PF: 0x0004,
  AF: 0x0010,
  ZF: 0x0040,
  SF: 0x0080,
  TF: 0x0100,
  IF: 0x0200,
  DF: 0x0400,
  OF: 0x0800,
  BASE_8086: 0x0002,
} as const;

export function unpackFlags(flags: number): FlagBits {
  return {
    cf: (flags & FLAG_MASKS.CF) !== 0,
    pf: (flags & FLAG_MASKS.PF) !== 0,
    af: (flags & FLAG_MASKS.AF) !== 0,
    zf: (flags & FLAG_MASKS.ZF) !== 0,
    sf: (flags & FLAG_MASKS.SF) !== 0,
    tf: (flags & FLAG_MASKS.TF) !== 0,
    if: (flags & FLAG_MASKS.IF) !== 0,
    df: (flags & FLAG_MASKS.DF) !== 0,
    of: (flags & FLAG_MASKS.OF) !== 0,
  };
}

export function packFlags(bits: FlagBits, current = FLAG_MASKS.BASE_8086): number {
  let f = (current & ~0x0fd5) | FLAG_MASKS.BASE_8086;
  if (bits.cf) f |= FLAG_MASKS.CF;
  if (bits.pf) f |= FLAG_MASKS.PF;
  if (bits.af) f |= FLAG_MASKS.AF;
  if (bits.zf) f |= FLAG_MASKS.ZF;
  if (bits.sf) f |= FLAG_MASKS.SF;
  if (bits.tf) f |= FLAG_MASKS.TF;
  if (bits.if) f |= FLAG_MASKS.IF;
  if (bits.df) f |= FLAG_MASKS.DF;
  if (bits.of) f |= FLAG_MASKS.OF;
  return f & 0xffff;
}

export interface SymbolEntry {
  name: string;
  segment: number;
  segmentName: string;
  offset: number;
  physAddr: number;
  size: 1 | 2 | 4 | 8 | 10;
  elements: number;
  kind: 'var' | 'label' | 'proc' | 'equ' | 'segment';
  value?: number;
  line: number;
}

export interface ListingEntry {
  line: number;
  segment: number;
  offset: number;
  physAddr: number;
  bytes: number[];
  source: string;
}

export interface MemPatch {
  physAddr: number;
  bytes: number[];
}

export interface BinfConfig {
  loadSegment: number;
  loadOffset: number;
  registers: Partial<RegisterState>;
  memPatches: MemPatch[];
}

export interface AssemblerError {
  line: number;
  column?: number;
  message: string;
  severity: 'error' | 'warning';
}

export interface ExeRelocation {
  offset: number;
  segment: number;
}

export interface AssemblerResult {
  ok: boolean;
  format: OutputFormat;
  binary: Uint8Array;
  codeImage: Uint8Array;
  loadSegment: number;
  loadOffset: number;
  initialRegisters: RegisterState;
  relocations: ExeRelocation[];
  binf?: BinfConfig;
  symbols: SymbolEntry[];
  listing: ListingEntry[];
  lineToAddr: Map<number, number>;
  addrToLine: Map<number, number>;
  startDevices: VirtualDeviceId[];
  errors: AssemblerError[];
  listingText: string;
  symbolText: string;
}

export interface DecodedInstruction {
  physAddr: number;
  segment: number;
  offset: number;
  length: number;
  bytes: number[];
  mnemonic: string;
  operands: string;
  text: string;
  isCall: boolean;
  isInt: boolean;
  isHlt: boolean;
  isRet: boolean;
}

export type VideoMode = 0x00 | 0x03 | 0x13;

export interface CursorPos {
  row: number;
  col: number;
}

export interface ScreenState {
  mode: VideoMode;
  cols: number;
  rows: number;
  activePage: number;
  cursorVisible: boolean;
  cursorStart: number;
  cursorEnd: number;
  cursors: CursorPos[];
  textVersion: number;
  vgaVersion: number;
  stdoutLog: string;
}

export interface MouseState {
  installed: boolean;
  visible: boolean;
  x: number;
  y: number;
  buttons: number; // bit0=left, bit1=right, bit2=middle
}

export interface KeyEvent8086 {
  ascii: number;
  scancode: number;
}

export type CpuStatus = 'ready' | 'running' | 'paused' | 'waiting_key' | 'halted' | 'error';

export interface StepResult {
  executed: DecodedInstruction | null;
  status: CpuStatus;
  changedRegs: Array<keyof RegisterState>;
  error?: string;
  stopConditionMatched?: string;
}

export interface StopCondition {
  enabled: boolean;
  expression: string;
}

export type VirtualDeviceId =
  | 'led_display'
  | 'traffic_lights'
  | 'stepper_motor'
  | 'thermometer'
  | 'robot'
  | 'printer'
  | 'simple'
  | 'vga_state';

export interface IoPortBus {
  readonly ports: Uint8Array; // 65536 bytes (emu8086.io)
  readonly hwInterrupts: Uint8Array; // 256 bytes (emu8086.hw)
  readByte(port: number): number;
  writeByte(port: number, value: number): void;
  readWord(port: number): number;
  writeWord(port: number, value: number): void;
  triggerHwInterrupt(intNum: number): void;
  subscribe(listener: (port: number, value: number, width: 1 | 2) => void): () => void;
}

export interface VDriveFile {
  path: string;
  data: Uint8Array;
  attrs: number;
  mtime: number;
}

export function physAddr(seg: number, off: number): number {
  // The 8086 has only 20 address lines: FFFF:0010 wraps to physical 0 (no A20).
  return (((seg & 0xffff) << 4) + (off & 0xffff)) & 0xfffff;
}

export function hex2(n: number): string {
  return (n & 0xff).toString(16).toUpperCase().padStart(2, '0');
}

export function hex4(n: number): string {
  return (n & 0xffff).toString(16).toUpperCase().padStart(4, '0');
}

export function hex5(n: number): string {
  return (n & 0xfffff).toString(16).toUpperCase().padStart(5, '0');
}
