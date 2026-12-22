import { initializeBiosAndIvt } from '../biosRom';
import { PortBus } from '../../devices/portBus';
import {
  AssemblerResult,
  CpuStatus,
  DecodedInstruction,
  FLAG_MASKS,
  KeyEvent8086,
  MouseState,
  RegisterState,
  ScreenState,
  StepResult,
  StopCondition,
  hex4,
  physAddr,
} from '../types';
import { disassembleOne } from './disassembler';
import {
  VirtualDrive,
  VirtualFloppy,
  VDriveSnapshot,
  dispatchBiosDosInterrupt,
} from './interrupts';

const PARITY_TABLE = new Uint8Array(256);
for (let i = 0; i < 256; i++) {
  let ones = 0;
  for (let b = 0; b < 8; b++) {
    if ((i >> b) & 1) ones++;
  }
  PARITY_TABLE[i] = (ones & 1) === 0 ? 1 : 0;
}

const MAX_UNDO_FRAMES = 500;

interface UndoFrame {
  regs: RegisterState;
  status: CpuStatus;
  errorMessage?: string;
  exitCode: number;
  stepCount: number;
  dtaSegment: number;
  dtaOffset: number;
  screen: ScreenState;
  mouse: MouseState;
  keyQueue: KeyEvent8086[];
  dosLineBuffer: number[];
  memDelta: Map<number, number>;
  portDelta: Map<number, number>;
  vdriveSnapshot?: VDriveSnapshot;
}

function defaultRegisters(): RegisterState {
  return {
    ax: 0,
    bx: 0,
    cx: 0,
    dx: 0,
    sp: 0xfffe,
    bp: 0,
    si: 0,
    di: 0,
    cs: 0x0100,
    ds: 0x0100,
    es: 0x0100,
    ss: 0x0100,
    ip: 0x0100,
    flags: FLAG_MASKS.BASE_8086 | FLAG_MASKS.IF,
  };
}

function defaultScreen(): ScreenState {
  return {
    mode: 0x03,
    cols: 80,
    rows: 25,
    activePage: 0,
    cursorVisible: true,
    cursorStart: 6,
    cursorEnd: 7,
    cursors: Array.from({ length: 8 }, () => ({ row: 0, col: 0 })),
    textVersion: 0,
    vgaVersion: 0,
    stdoutLog: '',
  };
}

function cloneScreen(s: ScreenState): ScreenState {
  return {
    ...s,
    cursors: s.cursors.map((c) => ({ ...c })),
  };
}

function sign8(v: number): number {
  const b = v & 0xff;
  return b >= 0x80 ? b - 0x100 : b;
}

function sign16(v: number): number {
  const w = v & 0xffff;
  return w >= 0x8000 ? w - 0x10000 : w;
}

export class Cpu8086 {
  readonly ram = new Uint8Array(0x100000); // 20 address lines; FFFF:0010 wraps to 0
  readonly portBus: PortBus;
  readonly vdrive = new VirtualDrive();
  readonly floppy = new VirtualFloppy();

  regs: RegisterState = defaultRegisters();
  prevRegs: RegisterState = defaultRegisters();
  status: CpuStatus = 'ready';
  errorMessage?: string;
  exitCode = 0;
  stepCount = 0;
  readonly breakpoints = new Set<number>();
  stopCondition: StopCondition = { enabled: false, expression: '' };

  dtaSegment = 0x0100;
  dtaOffset = 0x0080;

  screen: ScreenState = defaultScreen();
  mouse: MouseState = {
    installed: false,
    visible: false,
    x: 0,
    y: 0,
    buttons: 0,
  };

  keyQueue: KeyEvent8086[] = [];
  dosLineBuffer: number[] = [];
  onBeep?: () => void;

  private lastLoadedProgram: AssemblerResult | null = null;
  private undoHistory: UndoFrame[] = [];
  private activeUndo: UndoFrame | null = null;
  private inhibitIrqOnce = false;

  constructor(portBus?: PortBus) {
    this.portBus = portBus ?? new PortBus();
    this.reset();
  }

  reset(): void {
    this.ram.fill(0);
    this.portBus.reset();
    this.vdrive.reset();
    this.floppy.reset();
    initializeBiosAndIvt(this.ram, 80, 25);
    for (let addr = 0xb8000; addr < 0xc0000; addr += 2) {
      this.ram[addr] = 0x20;
      this.ram[addr + 1] = 0x07;
    }

    this.regs = defaultRegisters();
    this.prevRegs = defaultRegisters();
    this.status = 'ready';
    this.errorMessage = undefined;
    this.exitCode = 0;
    this.stepCount = 0;
    this.dtaSegment = 0x0100;
    this.dtaOffset = 0x0080;
    this.screen = defaultScreen();
    this.mouse = { installed: false, visible: false, x: 0, y: 0, buttons: 0 };
    this.keyQueue = [];
    this.dosLineBuffer = [];
    this.undoHistory = [];
    this.activeUndo = null;
    this.inhibitIrqOnce = false;
  }

  loadProgram(result: AssemblerResult): void {
    this.lastLoadedProgram = result;
    this.reset();

    const init = result.initialRegisters;
    this.regs = {
      ax: init.ax & 0xffff,
      bx: init.bx & 0xffff,
      cx: init.cx & 0xffff,
      dx: init.dx & 0xffff,
      sp: init.sp & 0xffff,
      bp: init.bp & 0xffff,
      si: init.si & 0xffff,
      di: init.di & 0xffff,
      cs: init.cs & 0xffff,
      ds: init.ds & 0xffff,
      es: init.es & 0xffff,
      ss: init.ss & 0xffff,
      ip: init.ip & 0xffff,
      flags: ((init.flags & 0x0fd5) | FLAG_MASKS.BASE_8086 | FLAG_MASKS.IF) & 0xffff,
    };
    this.prevRegs = { ...this.regs };

    if (result.format === 'com') {
      const pspSeg = result.loadSegment & 0xffff;
      this.writePhys8(physAddr(pspSeg, 0x0000), 0xcd);
      this.writePhys8(physAddr(pspSeg, 0x0001), 0x20);

      const basePhys = physAddr(result.loadSegment, result.loadOffset);
      this.ram.set(result.codeImage, basePhys);

      // Real emu8086 COM loader: [CS:0000]=CD 20 (INT 20h), [SS:FFFE]=0000h so RET pops 0000h -> INT 20h!
      // Also populate default.binf fallback at 0100:FFFE -> FF00h (HLT) if loaded at 0100h with IP=0000h.
      if ((result.loadOffset & 0xffff) === 0x0000 && pspSeg === 0x0100) {
        this.writePhys16(physAddr(0x0100, 0xfffe), 0xff00);
        this.writePhys8(physAddr(0x0100, 0xff00), 0xf4);
      } else {
        this.writePhys16(physAddr(this.regs.ss, 0xfffe), 0x0000);
      }

      this.dtaSegment = pspSeg;
      this.dtaOffset = 0x0080;
    } else if (result.format === 'exe') {
      const loadSeg = result.loadSegment & 0xffff;
      const basePhys = physAddr(loadSeg, 0);
      this.ram.set(result.codeImage, basePhys);

      for (const rel of result.relocations) {
        const p = physAddr((loadSeg + rel.segment) & 0xffff, rel.offset);
        const cur = this.ram[p] | (this.ram[p + 1] << 8);
        const next = (cur + loadSeg) & 0xffff;
        this.ram[p] = next & 0xff;
        this.ram[p + 1] = (next >> 8) & 0xff;
      }

      const pspSeg = (loadSeg - 0x10) & 0xffff;
      this.writePhys8(physAddr(pspSeg, 0x0000), 0xcd);
      this.writePhys8(physAddr(pspSeg, 0x0001), 0x20);
      this.regs.ds = pspSeg;
      this.regs.es = pspSeg;
      this.dtaSegment = pspSeg;
      this.dtaOffset = 0x0080;
    } else {
      const basePhys = physAddr(result.loadSegment, result.loadOffset);
      this.ram.set(result.codeImage, basePhys);
      if (result.format === 'boot') {
        this.floppy.data.set(result.codeImage.subarray(0, VirtualFloppy.SECTOR_SIZE), 0);
      }
      this.dtaSegment = this.regs.ds;
      this.dtaOffset = 0x0080;
    }

    if (result.binf?.memPatches) {
      for (const patch of result.binf.memPatches) {
        for (let i = 0; i < patch.bytes.length; i++) {
          const addr = (patch.physAddr + i) & 0xfffff;
          this.ram[addr] = patch.bytes[i] & 0xff;
        }
      }
    }

    this.status = 'ready';
  }

  reload(): void {
    if (this.lastLoadedProgram) {
      this.loadProgram(this.lastLoadedProgram);
    } else {
      this.reset();
    }
  }

  get canStepBack(): boolean {
    return this.undoHistory.length > 0;
  }

  get undoDepth(): number {
    return this.undoHistory.length;
  }

  // --- Key & Mouse inputs ---

  pushKey(asciiOrEvent: number | KeyEvent8086, scancode = 0): void {
    if (this.keyQueue.length >= 32) {
      this.onBeep?.();
      return;
    }
    if (typeof asciiOrEvent === 'object') {
      this.keyQueue.push({
        ascii: asciiOrEvent.ascii & 0xff,
        scancode: asciiOrEvent.scancode & 0xff,
      });
    } else {
      this.keyQueue.push({ ascii: asciiOrEvent & 0xff, scancode: scancode & 0xff });
    }
    if (this.status === 'waiting_key') {
      this.status = 'paused';
    }
  }

  pushString(text: string): void {
    for (let i = 0; i < text.length; i++) {
      const ch = text.charCodeAt(i);
      const ascii = ch === 10 ? 13 : ch & 0xff;
      this.pushKey(ascii, 0);
    }
  }

  popKey(): KeyEvent8086 | undefined {
    return this.keyQueue.shift();
  }

  peekKey(): KeyEvent8086 | undefined {
    return this.keyQueue[0];
  }

  clearKeys(): void {
    this.keyQueue = [];
  }

  setMouse(x: number, y: number, buttons: number): void {
    this.mouse.x = Math.max(0, x | 0);
    this.mouse.y = Math.max(0, y | 0);
    this.mouse.buttons = buttons & 0x07;
  }

  // --- Memory & Port helpers (recording undo deltas when activeUndo is open) ---

  readPhys8(addr: number): number {
    return this.ram[addr & 0xfffff];
  }

  readPhys16(addr: number): number {
    const a = addr & 0xfffff;
    const b = (addr + 1) & 0xfffff;
    return this.ram[a] | (this.ram[b] << 8);
  }

  writePhys8(addr: number, val: number): void {
    const a = addr & 0xfffff;
    if (this.activeUndo && !this.activeUndo.memDelta.has(a)) {
      this.activeUndo.memDelta.set(a, this.ram[a]);
    }
    this.ram[a] = val & 0xff;
  }

  writePhys16(addr: number, val: number): void {
    const w = val & 0xffff;
    this.writePhys8(addr, w & 0xff);
    this.writePhys8(addr + 1, (w >> 8) & 0xff);
  }

  readMem8(seg: number, off: number): number {
    return this.ram[physAddr(seg, off)];
  }

  readMem16(seg: number, off: number): number {
    const lo = this.ram[physAddr(seg, off)];
    const hi = this.ram[physAddr(seg, (off + 1) & 0xffff)];
    return lo | (hi << 8);
  }

  writeMem8(seg: number, off: number, val: number): void {
    this.writePhys8(physAddr(seg, off), val);
  }

  writeMem16(seg: number, off: number, val: number): void {
    const w = val & 0xffff;
    this.writeMem8(seg, off, w & 0xff);
    this.writeMem8(seg, (off + 1) & 0xffff, (w >> 8) & 0xff);
  }

  writeMem32(seg: number, off: number, val: number): void {
    this.writeMem16(seg, off, val & 0xffff);
    this.writeMem16(seg, (off + 2) & 0xffff, (val >>> 16) & 0xffff);
  }

  readByte(seg: number, off: number): number {
    return this.readMem8(seg, off);
  }

  readWord(seg: number, off: number): number {
    return this.readMem16(seg, off);
  }

  writeByte(seg: number, off: number, val: number): void {
    this.writeMem8(seg, off, val);
  }

  writeWord(seg: number, off: number, val: number): void {
    this.writeMem16(seg, off, val);
  }

  private writePort8(port: number, val: number): void {
    const p = port & 0xffff;
    if (this.activeUndo && !this.activeUndo.portDelta.has(p)) {
      this.activeUndo.portDelta.set(p, this.portBus.ports[p]);
    }
    this.portBus.writeByte(p, val);
  }

  private writePort16(port: number, val: number): void {
    const p = port & 0xffff;
    const pHi = (p + 1) & 0xffff;
    if (this.activeUndo) {
      if (!this.activeUndo.portDelta.has(p)) {
        this.activeUndo.portDelta.set(p, this.portBus.ports[p]);
      }
      if (!this.activeUndo.portDelta.has(pHi)) {
        this.activeUndo.portDelta.set(pHi, this.portBus.ports[pHi]);
      }
    }
    this.portBus.writeWord(p, val);
  }

  // --- Register helpers ---

  private getReg8(idx: number): number {
    switch (idx & 7) {
      case 0: return this.regs.ax & 0xff;
      case 1: return this.regs.cx & 0xff;
      case 2: return this.regs.dx & 0xff;
      case 3: return this.regs.bx & 0xff;
      case 4: return (this.regs.ax >> 8) & 0xff;
      case 5: return (this.regs.cx >> 8) & 0xff;
      case 6: return (this.regs.dx >> 8) & 0xff;
      case 7: return (this.regs.bx >> 8) & 0xff;
      default: return 0;
    }
  }

  private setReg8(idx: number, val: number): void {
    const b = val & 0xff;
    switch (idx & 7) {
      case 0: this.regs.ax = (this.regs.ax & 0xff00) | b; break;
      case 1: this.regs.cx = (this.regs.cx & 0xff00) | b; break;
      case 2: this.regs.dx = (this.regs.dx & 0xff00) | b; break;
      case 3: this.regs.bx = (this.regs.bx & 0xff00) | b; break;
      case 4: this.regs.ax = (this.regs.ax & 0x00ff) | (b << 8); break;
      case 5: this.regs.cx = (this.regs.cx & 0x00ff) | (b << 8); break;
      case 6: this.regs.dx = (this.regs.dx & 0x00ff) | (b << 8); break;
      case 7: this.regs.bx = (this.regs.bx & 0x00ff) | (b << 8); break;
    }
  }

  private getReg16(idx: number): number {
    switch (idx & 7) {
      case 0: return this.regs.ax;
      case 1: return this.regs.cx;
      case 2: return this.regs.dx;
      case 3: return this.regs.bx;
      case 4: return this.regs.sp;
      case 5: return this.regs.bp;
      case 6: return this.regs.si;
      case 7: return this.regs.di;
      default: return 0;
    }
  }

  private setReg16(idx: number, val: number): void {
    const w = val & 0xffff;
    switch (idx & 7) {
      case 0: this.regs.ax = w; break;
      case 1: this.regs.cx = w; break;
      case 2: this.regs.dx = w; break;
      case 3: this.regs.bx = w; break;
      case 4: this.regs.sp = w; break;
      case 5: this.regs.bp = w; break;
      case 6: this.regs.si = w; break;
      case 7: this.regs.di = w; break;
    }
  }

  private getSreg(idx: number): number {
    switch (idx & 3) {
      case 0: return this.regs.es;
      case 1: return this.regs.cs;
      case 2: return this.regs.ss;
      case 3: return this.regs.ds;
      default: return 0;
    }
  }

  private setSreg(idx: number, val: number): void {
    const w = val & 0xffff;
    switch (idx & 3) {
      case 0: this.regs.es = w; break;
      case 1: this.regs.cs = w; break;
      case 2: this.regs.ss = w; break;
      case 3: this.regs.ds = w; break;
    }
  }

  // --- Flag helpers ---

  private getFlag(mask: number): boolean {
    return (this.regs.flags & mask) !== 0;
  }

  private setFlag(mask: number, on: boolean): void {
    if (on) this.regs.flags |= mask;
    else this.regs.flags &= ~mask;
  }

  private setSzp8(res: number): void {
    const r = res & 0xff;
    this.setFlag(FLAG_MASKS.ZF, r === 0);
    this.setFlag(FLAG_MASKS.SF, (r & 0x80) !== 0);
    this.setFlag(FLAG_MASKS.PF, PARITY_TABLE[r] === 1);
  }

  private setSzp16(res: number): void {
    const r = res & 0xffff;
    this.setFlag(FLAG_MASKS.ZF, r === 0);
    this.setFlag(FLAG_MASKS.SF, (r & 0x8000) !== 0);
    this.setFlag(FLAG_MASKS.PF, PARITY_TABLE[r & 0xff] === 1);
  }

  private push16(val: number): void {
    this.regs.sp = (this.regs.sp - 2) & 0xffff;
    this.writeMem16(this.regs.ss, this.regs.sp, val & 0xffff);
  }

  private pop16(): number {
    const val = this.readMem16(this.regs.ss, this.regs.sp);
    this.regs.sp = (this.regs.sp + 2) & 0xffff;
    return val;
  }

  private fetch8(): number {
    const b = this.ram[physAddr(this.regs.cs, this.regs.ip)];
    this.regs.ip = (this.regs.ip + 1) & 0xffff;
    return b;
  }

  private fetch16(): number {
    const lo = this.fetch8();
    const hi = this.fetch8();
    return lo | (hi << 8);
  }

  // --- ALU operations ---

  private alu8(op: number, dst: number, src: number): number {
    const a = dst & 0xff;
    const b = src & 0xff;
    switch (op & 7) {
      case 0: // ADD
      case 2: { // ADC
        const c = op === 2 && this.getFlag(FLAG_MASKS.CF) ? 1 : 0;
        const sum = a + b + c;
        const res = sum & 0xff;
        this.setFlag(FLAG_MASKS.CF, sum > 0xff);
        this.setFlag(FLAG_MASKS.AF, ((a ^ b ^ res) & 0x10) !== 0);
        this.setFlag(FLAG_MASKS.OF, (((a ^ res) & (b ^ res)) & 0x80) !== 0);
        this.setSzp8(res);
        return res;
      }
      case 1: { // OR
        const res = a | b;
        this.setFlag(FLAG_MASKS.CF, false);
        this.setFlag(FLAG_MASKS.OF, false);
        this.setFlag(FLAG_MASKS.AF, false);
        this.setSzp8(res);
        return res;
      }
      case 3: // SBB
      case 5: // SUB
      case 7: { // CMP
        const c = op === 3 && this.getFlag(FLAG_MASKS.CF) ? 1 : 0;
        const diff = a - b - c;
        const res = diff & 0xff;
        this.setFlag(FLAG_MASKS.CF, diff < 0);
        this.setFlag(FLAG_MASKS.AF, ((a ^ b ^ res) & 0x10) !== 0);
        this.setFlag(FLAG_MASKS.OF, (((a ^ b) & (a ^ res)) & 0x80) !== 0);
        this.setSzp8(res);
        return op === 7 ? a : res;
      }
      case 4: { // AND
        const res = a & b;
        this.setFlag(FLAG_MASKS.CF, false);
        this.setFlag(FLAG_MASKS.OF, false);
        this.setFlag(FLAG_MASKS.AF, false);
        this.setSzp8(res);
        return res;
      }
      case 6: { // XOR
        const res = a ^ b;
        this.setFlag(FLAG_MASKS.CF, false);
        this.setFlag(FLAG_MASKS.OF, false);
        this.setFlag(FLAG_MASKS.AF, false);
        this.setSzp8(res);
        return res;
      }
      default:
        return a;
    }
  }

  private alu16(op: number, dst: number, src: number): number {
    const a = dst & 0xffff;
    const b = src & 0xffff;
    switch (op & 7) {
      case 0: // ADD
      case 2: { // ADC
        const c = op === 2 && this.getFlag(FLAG_MASKS.CF) ? 1 : 0;
        const sum = a + b + c;
        const res = sum & 0xffff;
        this.setFlag(FLAG_MASKS.CF, sum > 0xffff);
        this.setFlag(FLAG_MASKS.AF, ((a ^ b ^ res) & 0x10) !== 0);
        this.setFlag(FLAG_MASKS.OF, (((a ^ res) & (b ^ res)) & 0x8000) !== 0);
        this.setSzp16(res);
        return res;
      }
      case 1: { // OR
        const res = a | b;
        this.setFlag(FLAG_MASKS.CF, false);
        this.setFlag(FLAG_MASKS.OF, false);
        this.setFlag(FLAG_MASKS.AF, false);
        this.setSzp16(res);
        return res;
      }
      case 3: // SBB
      case 5: // SUB
      case 7: { // CMP
        const c = op === 3 && this.getFlag(FLAG_MASKS.CF) ? 1 : 0;
        const diff = a - b - c;
        const res = diff & 0xffff;
        this.setFlag(FLAG_MASKS.CF, diff < 0);
        this.setFlag(FLAG_MASKS.AF, ((a ^ b ^ res) & 0x10) !== 0);
        this.setFlag(FLAG_MASKS.OF, (((a ^ b) & (a ^ res)) & 0x8000) !== 0);
        this.setSzp16(res);
        return op === 7 ? a : res;
      }
      case 4: { // AND
        const res = a & b;
        this.setFlag(FLAG_MASKS.CF, false);
        this.setFlag(FLAG_MASKS.OF, false);
        this.setFlag(FLAG_MASKS.AF, false);
        this.setSzp16(res);
        return res;
      }
      case 6: { // XOR
        const res = a ^ b;
        this.setFlag(FLAG_MASKS.CF, false);
        this.setFlag(FLAG_MASKS.OF, false);
        this.setFlag(FLAG_MASKS.AF, false);
        this.setSzp16(res);
        return res;
      }
      default:
        return a;
    }
  }

  private inc8(val: number): number {
    const a = val & 0xff;
    const res = (a + 1) & 0xff;
    this.setFlag(FLAG_MASKS.AF, ((a ^ 1 ^ res) & 0x10) !== 0);
    this.setFlag(FLAG_MASKS.OF, a === 0x7f);
    this.setSzp8(res);
    return res;
  }

  private dec8(val: number): number {
    const a = val & 0xff;
    const res = (a - 1) & 0xff;
    this.setFlag(FLAG_MASKS.AF, ((a ^ 1 ^ res) & 0x10) !== 0);
    this.setFlag(FLAG_MASKS.OF, a === 0x80);
    this.setSzp8(res);
    return res;
  }

  private inc16(val: number): number {
    const a = val & 0xffff;
    const res = (a + 1) & 0xffff;
    this.setFlag(FLAG_MASKS.AF, ((a ^ 1 ^ res) & 0x10) !== 0);
    this.setFlag(FLAG_MASKS.OF, a === 0x7fff);
    this.setSzp16(res);
    return res;
  }

  private dec16(val: number): number {
    const a = val & 0xffff;
    const res = (a - 1) & 0xffff;
    this.setFlag(FLAG_MASKS.AF, ((a ^ 1 ^ res) & 0x10) !== 0);
    this.setFlag(FLAG_MASKS.OF, a === 0x8000);
    this.setSzp16(res);
    return res;
  }

  private shift8(op: number, val: number, count: number): number {
    let v = val & 0xff;
    // The 8086 (D0-D3) does not mask the count; only the 80186 (C0/C1) does.
    const cnt = count;
    if (cnt === 0) return v;

    let cf = this.getFlag(FLAG_MASKS.CF);
    let of = this.getFlag(FLAG_MASKS.OF);

    for (let i = 0; i < cnt; i++) {
      switch (op & 7) {
        case 0: { // ROL
          const msb = (v >> 7) & 1;
          v = ((v << 1) | msb) & 0xff;
          cf = msb === 1;
          of = ((v >> 7) & 1) !== (cf ? 1 : 0);
          break;
        }
        case 1: { // ROR
          const lsb = v & 1;
          v = ((v >> 1) | (lsb << 7)) & 0xff;
          cf = lsb === 1;
          of = (((v >> 7) ^ (v >> 6)) & 1) === 1;
          break;
        }
        case 2: { // RCL
          const msb = (v >> 7) & 1;
          v = ((v << 1) | (cf ? 1 : 0)) & 0xff;
          cf = msb === 1;
          of = ((v >> 7) & 1) !== (cf ? 1 : 0);
          break;
        }
        case 3: { // RCR
          const lsb = v & 1;
          const oldMsb = (v >> 7) & 1;
          of = oldMsb !== (cf ? 1 : 0);
          v = ((v >> 1) | ((cf ? 1 : 0) << 7)) & 0xff;
          cf = lsb === 1;
          break;
        }
        case 4:
        case 6: { // SHL/SAL
          const msb = (v >> 7) & 1;
          v = (v << 1) & 0xff;
          cf = msb === 1;
          of = ((v >> 7) & 1) !== (cf ? 1 : 0);
          break;
        }
        case 5: { // SHR
          const lsb = v & 1;
          of = (v & 0x80) !== 0;
          v = (v >>> 1) & 0xff;
          cf = lsb === 1;
          break;
        }
        case 7: { // SAR
          const lsb = v & 1;
          v = ((v >> 1) | (v & 0x80)) & 0xff;
          cf = lsb === 1;
          of = false;
          break;
        }
      }
    }

    this.setFlag(FLAG_MASKS.CF, cf);
    this.setFlag(FLAG_MASKS.OF, of);
    if ((op & 7) >= 4) {
      this.setSzp8(v);
    }
    return v;
  }

  private shift16(op: number, val: number, count: number): number {
    let v = val & 0xffff;
    // The 8086 (D0-D3) does not mask the count; only the 80186 (C0/C1) does.
    const cnt = count;
    if (cnt === 0) return v;

    let cf = this.getFlag(FLAG_MASKS.CF);
    let of = this.getFlag(FLAG_MASKS.OF);

    for (let i = 0; i < cnt; i++) {
      switch (op & 7) {
        case 0: { // ROL
          const msb = (v >> 15) & 1;
          v = ((v << 1) | msb) & 0xffff;
          cf = msb === 1;
          of = ((v >> 15) & 1) !== (cf ? 1 : 0);
          break;
        }
        case 1: { // ROR
          const lsb = v & 1;
          v = ((v >> 1) | (lsb << 15)) & 0xffff;
          cf = lsb === 1;
          of = (((v >> 15) ^ (v >> 14)) & 1) === 1;
          break;
        }
        case 2: { // RCL
          const msb = (v >> 15) & 1;
          v = ((v << 1) | (cf ? 1 : 0)) & 0xffff;
          cf = msb === 1;
          of = ((v >> 15) & 1) !== (cf ? 1 : 0);
          break;
        }
        case 3: { // RCR
          const lsb = v & 1;
          const oldMsb = (v >> 15) & 1;
          of = oldMsb !== (cf ? 1 : 0);
          v = ((v >> 1) | ((cf ? 1 : 0) << 15)) & 0xffff;
          cf = lsb === 1;
          break;
        }
        case 4:
        case 6: { // SHL/SAL
          const msb = (v >> 15) & 1;
          v = (v << 1) & 0xffff;
          cf = msb === 1;
          of = ((v >> 15) & 1) !== (cf ? 1 : 0);
          break;
        }
        case 5: { // SHR
          const lsb = v & 1;
          of = (v & 0x8000) !== 0;
          v = (v >>> 1) & 0xffff;
          cf = lsb === 1;
          break;
        }
        case 7: { // SAR
          const lsb = v & 1;
          v = ((v >> 1) | (v & 0x8000)) & 0xffff;
          cf = lsb === 1;
          of = false;
          break;
        }
      }
    }

    this.setFlag(FLAG_MASKS.CF, cf);
    this.setFlag(FLAG_MASKS.OF, of);
    if ((op & 7) >= 4) {
      this.setSzp16(v);
    }
    return v;
  }

  // --- ModR/M decoding & effective address calculation ---

  private decodeModRmAddr(segOverride: number | null): {
    mod: number;
    reg: number;
    rm: number;
    seg: number;
    off: number;
  } {
    const modrm = this.fetch8();
    const mod = (modrm >> 6) & 3;
    const reg = (modrm >> 3) & 7;
    const rm = modrm & 7;

    if (mod === 3) {
      return { mod, reg, rm, seg: 0, off: 0 };
    }

    let defaultSeg = this.regs.ds;
    let off = 0;

    if (mod === 0 && rm === 6) {
      off = this.fetch16();
    } else {
      switch (rm) {
        case 0: off = (this.regs.bx + this.regs.si) & 0xffff; break;
        case 1: off = (this.regs.bx + this.regs.di) & 0xffff; break;
        case 2: off = (this.regs.bp + this.regs.si) & 0xffff; defaultSeg = this.regs.ss; break;
        case 3: off = (this.regs.bp + this.regs.di) & 0xffff; defaultSeg = this.regs.ss; break;
        case 4: off = this.regs.si; break;
        case 5: off = this.regs.di; break;
        case 6: off = this.regs.bp; defaultSeg = this.regs.ss; break;
        case 7: off = this.regs.bx; break;
      }
      if (mod === 1) {
        off = (off + sign8(this.fetch8())) & 0xffff;
      } else if (mod === 2) {
        off = (off + this.fetch16()) & 0xffff;
      }
    }

    return {
      mod,
      reg,
      rm,
      seg: segOverride !== null ? segOverride : defaultSeg,
      off,
    };
  }

  private readRm8(m: { mod: number; rm: number; seg: number; off: number }): number {
    return m.mod === 3 ? this.getReg8(m.rm) : this.readMem8(m.seg, m.off);
  }

  private writeRm8(m: { mod: number; rm: number; seg: number; off: number }, val: number): void {
    if (m.mod === 3) this.setReg8(m.rm, val);
    else this.writeMem8(m.seg, m.off, val);
  }

  private readRm16(m: { mod: number; rm: number; seg: number; off: number }): number {
    return m.mod === 3 ? this.getReg16(m.rm) : this.readMem16(m.seg, m.off);
  }

  private writeRm16(m: { mod: number; rm: number; seg: number; off: number }, val: number): void {
    if (m.mod === 3) this.setReg16(m.rm, val);
    else this.writeMem16(m.seg, m.off, val);
  }

  private evalJcc(cc: number): boolean {
    const cf = this.getFlag(FLAG_MASKS.CF);
    const pf = this.getFlag(FLAG_MASKS.PF);
    const zf = this.getFlag(FLAG_MASKS.ZF);
    const sf = this.getFlag(FLAG_MASKS.SF);
    const of = this.getFlag(FLAG_MASKS.OF);
    switch (cc & 0x0f) {
      case 0x0: return of;
      case 0x1: return !of;
      case 0x2: return cf;
      case 0x3: return !cf;
      case 0x4: return zf;
      case 0x5: return !zf;
      case 0x6: return cf || zf;
      case 0x7: return !cf && !zf;
      case 0x8: return sf;
      case 0x9: return !sf;
      case 0xa: return pf;
      case 0xb: return !pf;
      case 0xc: return sf !== of;
      case 0xd: return sf === of;
      case 0xe: return zf || sf !== of;
      case 0xf: return !zf && sf === of;
      default: return false;
    }
  }

  // --- Interrupts ---

  private invokeInterrupt(intNum: number, retryIp: number): 'continue' | 'halt' | 'waiting_key' {
    const vec = intNum & 0xff;
    const vecOff = this.readPhys16(vec * 4);
    const vecSeg = this.readPhys16(vec * 4 + 2);
    const stubPhys = physAddr(vecSeg, vecOff);

    // Check if IVT points to an emu8086 BIOS hypercall stub: FF FF CD <int> CF
    if (
      this.ram[stubPhys] === 0xff &&
      this.ram[stubPhys + 1] === 0xff &&
      this.ram[stubPhys + 2] === 0xcd &&
      this.ram[stubPhys + 4] === 0xcf
    ) {
      const stubInt = this.ram[stubPhys + 3];
      if (stubInt === 0x21 && this.activeUndo && !this.activeUndo.vdriveSnapshot) {
        this.activeUndo.vdriveSnapshot = this.vdrive.cloneState();
      }
      const res = dispatchBiosDosInterrupt(this, stubInt);
      if (res === 'waiting_key') {
        this.regs.ip = retryIp;
        return 'waiting_key';
      }
      return res;
    }

    // Real IVT vector dispatch into RAM/custom ISR
    this.push16(this.regs.flags);
    this.push16(this.regs.cs);
    this.push16(this.regs.ip);
    this.setFlag(FLAG_MASKS.IF, false);
    this.setFlag(FLAG_MASKS.TF, false);
    this.regs.cs = vecSeg;
    this.regs.ip = vecOff;
    return 'continue';
  }

  private pollHardwareInterrupts(): void {
    if (!this.getFlag(FLAG_MASKS.IF)) return;
    const hw = this.portBus.hwInterrupts;
    for (let vec = 0; vec < 256; vec++) {
      if (hw[vec] !== 0) {
        hw[vec] = 0;
        const vecOff = this.readPhys16(vec * 4);
        const vecSeg = this.readPhys16(vec * 4 + 2);
        this.push16(this.regs.flags);
        this.push16(this.regs.cs);
        this.push16(this.regs.ip);
        this.setFlag(FLAG_MASKS.IF, false);
        this.setFlag(FLAG_MASKS.TF, false);
        this.regs.cs = vecSeg;
        this.regs.ip = vecOff;
        break;
      }
    }
  }

  // --- Execution ---

  step(): StepResult {
    if (this.status === 'halted' || this.status === 'error') {
      return { executed: null, status: this.status, changedRegs: [], error: this.errorMessage };
    }

    const startRegs: RegisterState = { ...this.regs };
    this.prevRegs = { ...this.regs };
    const undoFrame: UndoFrame = {
      regs: { ...this.regs },
      status: this.status,
      errorMessage: this.errorMessage,
      exitCode: this.exitCode,
      stepCount: this.stepCount,
      dtaSegment: this.dtaSegment,
      dtaOffset: this.dtaOffset,
      screen: cloneScreen(this.screen),
      mouse: { ...this.mouse },
      keyQueue: this.keyQueue.map((k) => ({ ...k })),
      dosLineBuffer: [...this.dosLineBuffer],
      memDelta: new Map(),
      portDelta: new Map(),
    };

    this.activeUndo = undoFrame;
    this.status = 'running';

    // Check hardware IRQ before fetching next instruction (inside undoFrame so stepBack restores IRQ pushes)
    if (this.inhibitIrqOnce) {
      this.inhibitIrqOnce = false;
    } else {
      this.pollHardwareInterrupts();
    }

    const startCs = this.regs.cs;
    const startIp = this.regs.ip;
    const decoded = disassembleOne(this.ram, startCs, startIp);

    let outcome: 'continue' | 'halt' | 'waiting_key' = 'continue';
    try {
      outcome = this.executeOne(startIp);
    } catch (err) {
      this.errorMessage = err instanceof Error ? err.message : String(err);
      this.status = 'error';
      this.activeUndo = null;
      return {
        executed: decoded,
        status: 'error',
        changedRegs: this.diffRegs(startRegs),
        error: this.errorMessage,
      };
    }

    this.activeUndo = null;

    if (outcome === 'waiting_key') {
      // Roll back partial undo frame (e.g. if INT 21h/0Ah echoed some chars before waiting)
      // Wait: if INT 21h/0Ah echoed chars, keep screen/lineBuffer progress! Only restore IP so re-step retries.
      this.status = 'waiting_key';
      return {
        executed: decoded,
        status: 'waiting_key',
        changedRegs: this.diffRegs(startRegs),
      };
    }

    this.stepCount++;
    this.undoHistory.push(undoFrame);
    if (this.undoHistory.length > MAX_UNDO_FRAMES) {
      this.undoHistory.shift();
    }

    if (outcome === 'halt') {
      this.status = this.errorMessage ? 'error' : 'halted';
    } else {
      this.status = 'paused';
    }

    return {
      executed: decoded,
      status: this.status,
      changedRegs: this.diffRegs(startRegs),
      error: this.errorMessage,
    };
  }

  stepOver(): StepResult {
    if (this.status === 'halted' || this.status === 'error') {
      return { executed: null, status: this.status, changedRegs: [], error: this.errorMessage };
    }
    const startRegs = { ...this.regs };
    const first = disassembleOne(this.ram, this.regs.cs, this.regs.ip);
    const shouldStepOver =
      first.isCall ||
      first.isInt ||
      first.mnemonic.startsWith('loop');

    if (!shouldStepOver) {
      return this.step();
    }

    const retSeg = this.regs.cs;
    const retOff = (this.regs.ip + first.length) & 0xffff;

    let last = this.step();
    let guard = 0;
    while (
      (last.status === 'paused' || last.status === 'running') &&
      (this.regs.cs !== retSeg || this.regs.ip !== retOff) &&
      guard < 500_000
    ) {
      last = this.step();
      guard++;
    }

    return {
      executed: first,
      status: last.status,
      changedRegs: this.diffRegs(startRegs),
      error: last.error,
    };
  }

  stepBack(): boolean {
    const frame = this.undoHistory.pop();
    if (!frame) return false;

    for (const [addr, prevByte] of frame.memDelta.entries()) {
      this.ram[addr] = prevByte;
    }
    for (const [port, prevVal] of frame.portDelta.entries()) {
      this.portBus.ports[port] = prevVal;
    }
    if (frame.vdriveSnapshot) {
      this.vdrive.restoreState(frame.vdriveSnapshot);
    }

    this.regs = { ...frame.regs };
    this.prevRegs = { ...frame.regs };
    this.status = frame.status === 'running' ? 'paused' : frame.status;
    this.errorMessage = frame.errorMessage;
    this.exitCode = frame.exitCode;
    this.stepCount = frame.stepCount;
    this.dtaSegment = frame.dtaSegment;
    this.dtaOffset = frame.dtaOffset;
    this.screen = cloneScreen(frame.screen);
    this.mouse = { ...frame.mouse };
    this.keyQueue = frame.keyQueue.map((k) => ({ ...k }));
    this.dosLineBuffer = [...frame.dosLineBuffer];
    return true;
  }

  runBatch(maxSteps = 10000, stopCondition?: string): StepResult {
    const startRegs = { ...this.regs };
    const activeCond =
      stopCondition !== undefined
        ? stopCondition
        : this.stopCondition.enabled
          ? this.stopCondition.expression
          : undefined;
    let last: StepResult = {
      executed: null,
      status: this.status,
      changedRegs: [],
      error: this.errorMessage,
    };

    for (let i = 0; i < maxSteps; i++) {
      if (
        this.status === 'halted' ||
        this.status === 'error' ||
        this.status === 'waiting_key'
      ) {
        break;
      }
      last = this.step();
      if (last.status === 'halted' || last.status === 'error' || last.status === 'waiting_key') {
        break;
      }
      if (this.breakpoints.has(physAddr(this.regs.cs, this.regs.ip))) {
        this.status = 'paused';
        last.status = 'paused';
        break;
      }
      if (activeCond && activeCond.trim()) {
        try {
          if (this.evaluateCondition(activeCond)) {
            last.stopConditionMatched = activeCond;
            this.status = 'paused';
            last.status = 'paused';
            break;
          }
        } catch {
          // Ignore invalid transient condition during execution
        }
      }
    }

    return {
      executed: last.executed,
      status: this.status,
      changedRegs: this.diffRegs(startRegs),
      error: last.error,
      stopConditionMatched: last.stopConditionMatched,
    };
  }

  private diffRegs(prev: RegisterState): Array<keyof RegisterState> {
    const changed: Array<keyof RegisterState> = [];
    const keys: Array<keyof RegisterState> = [
      'ax', 'bx', 'cx', 'dx', 'sp', 'bp', 'si', 'di',
      'cs', 'ds', 'es', 'ss', 'ip', 'flags',
    ];
    for (const k of keys) {
      if (this.regs[k] !== prev[k]) changed.push(k);
    }
    return changed;
  }

  private executeOne(startIp: number): 'continue' | 'halt' | 'waiting_key' {
    // Recognize emu8086 BIOS hypercall FF FF CD <int>
    if (
      this.ram[physAddr(this.regs.cs, this.regs.ip)] === 0xff &&
      this.ram[physAddr(this.regs.cs, (this.regs.ip + 1) & 0xffff)] === 0xff &&
      this.ram[physAddr(this.regs.cs, (this.regs.ip + 2) & 0xffff)] === 0xcd
    ) {
      this.fetch8();
      this.fetch8();
      this.fetch8();
      const intNum = this.fetch8();
      if (intNum === 0x21 && this.activeUndo && !this.activeUndo.vdriveSnapshot) {
        this.activeUndo.vdriveSnapshot = this.vdrive.cloneState();
      }
      const res = dispatchBiosDosInterrupt(this, intNum);
      if (res === 'waiting_key') {
        this.regs.ip = startIp;
        return 'waiting_key';
      }
      return res;
    }

    // Parse prefixes
    let segOverride: number | null = null;
    let repPrefix: 'rep' | 'repne' | null = null;

    for (let i = 0; i < 6; i++) {
      const b = this.ram[physAddr(this.regs.cs, this.regs.ip)];
      if (b === 0x26) { segOverride = this.regs.es; this.fetch8(); }
      else if (b === 0x2e) { segOverride = this.regs.cs; this.fetch8(); }
      else if (b === 0x36) { segOverride = this.regs.ss; this.fetch8(); }
      else if (b === 0x3e) { segOverride = this.regs.ds; this.fetch8(); }
      else if (b === 0xf0) { this.fetch8(); } // LOCK
      else if (b === 0xf2) { repPrefix = 'repne'; this.fetch8(); }
      else if (b === 0xf3) { repPrefix = 'rep'; this.fetch8(); }
      else break;
    }

    const op = this.fetch8();

    // Standard ALU 00..3F
    if ((op & 0xc0) === 0x00 && (op & 7) < 6) {
      const aluOp = (op >> 3) & 7;
      const mode = op & 7;
      if (mode === 0) {
        const m = this.decodeModRmAddr(segOverride);
        const res = this.alu8(aluOp, this.readRm8(m), this.getReg8(m.reg));
        if (aluOp !== 7) this.writeRm8(m, res);
      } else if (mode === 1) {
        const m = this.decodeModRmAddr(segOverride);
        const res = this.alu16(aluOp, this.readRm16(m), this.getReg16(m.reg));
        if (aluOp !== 7) this.writeRm16(m, res);
      } else if (mode === 2) {
        const m = this.decodeModRmAddr(segOverride);
        const res = this.alu8(aluOp, this.getReg8(m.reg), this.readRm8(m));
        if (aluOp !== 7) this.setReg8(m.reg, res);
      } else if (mode === 3) {
        const m = this.decodeModRmAddr(segOverride);
        const res = this.alu16(aluOp, this.getReg16(m.reg), this.readRm16(m));
        if (aluOp !== 7) this.setReg16(m.reg, res);
      } else if (mode === 4) {
        const imm = this.fetch8();
        const res = this.alu8(aluOp, this.regs.ax & 0xff, imm);
        if (aluOp !== 7) this.setReg8(0, res);
      } else {
        const imm = this.fetch16();
        const res = this.alu16(aluOp, this.regs.ax, imm);
        if (aluOp !== 7) this.regs.ax = res;
      }
      return 'continue';
    }

    // INC / DEC / PUSH / POP r16
    if (op >= 0x40 && op <= 0x47) {
      const idx = op & 7;
      this.setReg16(idx, this.inc16(this.getReg16(idx)));
      return 'continue';
    }
    if (op >= 0x48 && op <= 0x4f) {
      const idx = op & 7;
      this.setReg16(idx, this.dec16(this.getReg16(idx)));
      return 'continue';
    }
    if (op >= 0x50 && op <= 0x57) {
      const idx = op & 7;
      if (idx === 4) {
        // 8086 PUSH SP pushes decremented SP
        this.regs.sp = (this.regs.sp - 2) & 0xffff;
        this.writeMem16(this.regs.ss, this.regs.sp, this.regs.sp);
      } else {
        this.push16(this.getReg16(idx));
      }
      return 'continue';
    }
    if (op >= 0x58 && op <= 0x5f) {
      const val = this.pop16();
      this.setReg16(op & 7, val);
      return 'continue';
    }

    // Jcc 70..7F
    if (op >= 0x70 && op <= 0x7f) {
      const disp = sign8(this.fetch8());
      if (this.evalJcc(op & 0x0f)) {
        this.regs.ip = (this.regs.ip + disp) & 0xffff;
      }
      return 'continue';
    }

    // XCHG AX, r16 (91..97)
    if (op >= 0x91 && op <= 0x97) {
      const idx = op & 7;
      const tmp = this.regs.ax;
      this.regs.ax = this.getReg16(idx);
      this.setReg16(idx, tmp);
      return 'continue';
    }

    // MOV r8, imm8 (B0..B7)
    if (op >= 0xb0 && op <= 0xb7) {
      this.setReg8(op & 7, this.fetch8());
      return 'continue';
    }

    // MOV r16, imm16 (B8..BF)
    if (op >= 0xb8 && op <= 0xbf) {
      this.setReg16(op & 7, this.fetch16());
      return 'continue';
    }

    // FPU ESC D8..DF (consume ModR/M as NOP on 8086 without x87)
    if (op >= 0xd8 && op <= 0xdf) {
      this.decodeModRmAddr(segOverride);
      return 'continue';
    }

    switch (op) {
      case 0x06: this.push16(this.regs.es); return 'continue';
      case 0x07: this.regs.es = this.pop16(); return 'continue';
      case 0x0e: this.push16(this.regs.cs); return 'continue';
      case 0x0f: this.regs.cs = this.pop16(); return 'continue';
      case 0x16: this.push16(this.regs.ss); return 'continue';
      case 0x17:
        this.regs.ss = this.pop16();
        this.inhibitIrqOnce = true;
        return 'continue';
      case 0x1e: this.push16(this.regs.ds); return 'continue';
      case 0x1f: this.regs.ds = this.pop16(); return 'continue';

      case 0x27: { // DAA
        let al = this.regs.ax & 0xff;
        const oldAl = al;
        const oldCf = this.getFlag(FLAG_MASKS.CF);
        // The 8086 compares with 9Fh instead of 99h when AF is already set.
        const limit = this.getFlag(FLAG_MASKS.AF) ? 0x9f : 0x99;
        let newCf = false;
        if ((oldAl & 0x0f) > 9 || this.getFlag(FLAG_MASKS.AF)) {
          const sum = al + 6;
          al = sum & 0xff;
          newCf = oldCf || sum > 0xff;
          this.setFlag(FLAG_MASKS.AF, true);
        } else {
          this.setFlag(FLAG_MASKS.AF, false);
        }
        if (oldAl > limit || oldCf) {
          al = (al + 0x60) & 0xff;
          newCf = true;
        }
        this.setFlag(FLAG_MASKS.CF, newCf);
        this.setSzp8(al);
        this.setReg8(0, al);
        return 'continue';
      }

      case 0x2f: { // DAS
        let al = this.regs.ax & 0xff;
        const oldAl = al;
        const oldCf = this.getFlag(FLAG_MASKS.CF);
        // The 8086 compares with 9Fh instead of 99h when AF is already set.
        const limit = this.getFlag(FLAG_MASKS.AF) ? 0x9f : 0x99;
        let newCf = false;
        if ((oldAl & 0x0f) > 9 || this.getFlag(FLAG_MASKS.AF)) {
          al = (al - 6) & 0xff; // the 8086 ignores a borrow here, later CPUs set CF
          this.setFlag(FLAG_MASKS.AF, true);
        } else {
          this.setFlag(FLAG_MASKS.AF, false);
        }
        if (oldAl > limit || oldCf) {
          al = (al - 0x60) & 0xff;
          newCf = true;
        }
        this.setFlag(FLAG_MASKS.CF, newCf);
        this.setSzp8(al);
        this.setReg8(0, al);
        return 'continue';
      }

      case 0x37: { // AAA
        let al = this.regs.ax & 0xff;
        let ah = (this.regs.ax >> 8) & 0xff;
        if ((al & 0x0f) > 9 || this.getFlag(FLAG_MASKS.AF)) {
          al = (al + 6) & 0x0f;
          ah = (ah + 1) & 0xff;
          this.setFlag(FLAG_MASKS.AF, true);
          this.setFlag(FLAG_MASKS.CF, true);
        } else {
          al &= 0x0f;
          this.setFlag(FLAG_MASKS.AF, false);
          this.setFlag(FLAG_MASKS.CF, false);
        }
        this.regs.ax = (ah << 8) | al;
        return 'continue';
      }

      case 0x3f: { // AAS
        let al = this.regs.ax & 0xff;
        let ah = (this.regs.ax >> 8) & 0xff;
        if ((al & 0x0f) > 9 || this.getFlag(FLAG_MASKS.AF)) {
          al = (al - 6) & 0x0f;
          ah = (ah - 1) & 0xff;
          this.setFlag(FLAG_MASKS.AF, true);
          this.setFlag(FLAG_MASKS.CF, true);
        } else {
          al &= 0x0f;
          this.setFlag(FLAG_MASKS.AF, false);
          this.setFlag(FLAG_MASKS.CF, false);
        }
        this.regs.ax = (ah << 8) | al;
        return 'continue';
      }

      // 80186 instructions
      case 0x60: { // PUSHA
        const tempSp = this.regs.sp;
        this.push16(this.regs.ax);
        this.push16(this.regs.cx);
        this.push16(this.regs.dx);
        this.push16(this.regs.bx);
        this.push16(tempSp);
        this.push16(this.regs.bp);
        this.push16(this.regs.si);
        this.push16(this.regs.di);
        return 'continue';
      }

      case 0x61: { // POPA
        this.regs.di = this.pop16();
        this.regs.si = this.pop16();
        this.regs.bp = this.pop16();
        this.pop16(); // discard SP
        this.regs.bx = this.pop16();
        this.regs.dx = this.pop16();
        this.regs.cx = this.pop16();
        this.regs.ax = this.pop16();
        return 'continue';
      }

      case 0x62: { // BOUND r16, m16&16
        const m = this.decodeModRmAddr(segOverride);
        const val = sign16(this.getReg16(m.reg));
        const lo = sign16(this.readMem16(m.seg, m.off));
        const hi = sign16(this.readMem16(m.seg, (m.off + 2) & 0xffff));
        if (val < lo || val > hi) {
          return this.invokeInterrupt(5, startIp);
        }
        return 'continue';
      }

      case 0x68: this.push16(this.fetch16()); return 'continue';
      case 0x6a: this.push16(sign8(this.fetch8()) & 0xffff); return 'continue';

      case 0x69: { // IMUL r16, r/m16, imm16
        const m = this.decodeModRmAddr(segOverride);
        const a = sign16(this.readRm16(m));
        const b = sign16(this.fetch16());
        const prod = a * b;
        this.setReg16(m.reg, prod & 0xffff);
        const ovf = prod < -32768 || prod > 32767;
        this.setFlag(FLAG_MASKS.CF, ovf);
        this.setFlag(FLAG_MASKS.OF, ovf);
        return 'continue';
      }

      case 0x6b: { // IMUL r16, r/m16, imm8
        const m = this.decodeModRmAddr(segOverride);
        const a = sign16(this.readRm16(m));
        const b = sign8(this.fetch8());
        const prod = a * b;
        this.setReg16(m.reg, prod & 0xffff);
        const ovf = prod < -32768 || prod > 32767;
        this.setFlag(FLAG_MASKS.CF, ovf);
        this.setFlag(FLAG_MASKS.OF, ovf);
        return 'continue';
      }

      case 0x6c: // INSB
      case 0x6d: // INSW
      case 0x6e: // OUTSB
      case 0x6f: { // OUTSW
        const isWord = op === 0x6d || op === 0x6f;
        const isIn = op === 0x6c || op === 0x6d;
        const stepSize = (isWord ? 2 : 1) * (this.getFlag(FLAG_MASKS.DF) ? -1 : 1);
        const srcSeg = segOverride !== null ? segOverride : this.regs.ds;
        const count = repPrefix ? this.regs.cx : 1;
        for (let i = 0; i < count; i++) {
          if (isIn) {
            if (isWord) {
              this.writeMem16(this.regs.es, this.regs.di, this.portBus.readWord(this.regs.dx));
            } else {
              this.writeMem8(this.regs.es, this.regs.di, this.portBus.readByte(this.regs.dx));
            }
            this.regs.di = (this.regs.di + stepSize) & 0xffff;
          } else {
            if (isWord) {
              this.writePort16(this.regs.dx, this.readMem16(srcSeg, this.regs.si));
            } else {
              this.writePort8(this.regs.dx, this.readMem8(srcSeg, this.regs.si));
            }
            this.regs.si = (this.regs.si + stepSize) & 0xffff;
          }
          if (repPrefix) this.regs.cx = (this.regs.cx - 1) & 0xffff;
        }
        return 'continue';
      }

      // Immediate ALU 80..83
      case 0x80:
      case 0x82: {
        const m = this.decodeModRmAddr(segOverride);
        const imm = this.fetch8();
        const res = this.alu8(m.reg, this.readRm8(m), imm);
        if (m.reg !== 7) this.writeRm8(m, res);
        return 'continue';
      }
      case 0x81: {
        const m = this.decodeModRmAddr(segOverride);
        const imm = this.fetch16();
        const res = this.alu16(m.reg, this.readRm16(m), imm);
        if (m.reg !== 7) this.writeRm16(m, res);
        return 'continue';
      }
      case 0x83: {
        const m = this.decodeModRmAddr(segOverride);
        const imm = sign8(this.fetch8()) & 0xffff;
        const res = this.alu16(m.reg, this.readRm16(m), imm);
        if (m.reg !== 7) this.writeRm16(m, res);
        return 'continue';
      }

      case 0x84: {
        const m = this.decodeModRmAddr(segOverride);
        this.alu8(4, this.readRm8(m), this.getReg8(m.reg));
        return 'continue';
      }
      case 0x85: {
        const m = this.decodeModRmAddr(segOverride);
        this.alu16(4, this.readRm16(m), this.getReg16(m.reg));
        return 'continue';
      }
      case 0x86: {
        const m = this.decodeModRmAddr(segOverride);
        const a = this.readRm8(m);
        const b = this.getReg8(m.reg);
        this.writeRm8(m, b);
        this.setReg8(m.reg, a);
        return 'continue';
      }
      case 0x87: {
        const m = this.decodeModRmAddr(segOverride);
        const a = this.readRm16(m);
        const b = this.getReg16(m.reg);
        this.writeRm16(m, b);
        this.setReg16(m.reg, a);
        return 'continue';
      }
      case 0x88: {
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm8(m, this.getReg8(m.reg));
        return 'continue';
      }
      case 0x89: {
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm16(m, this.getReg16(m.reg));
        return 'continue';
      }
      case 0x8a: {
        const m = this.decodeModRmAddr(segOverride);
        this.setReg8(m.reg, this.readRm8(m));
        return 'continue';
      }
      case 0x8b: {
        const m = this.decodeModRmAddr(segOverride);
        this.setReg16(m.reg, this.readRm16(m));
        return 'continue';
      }
      case 0x8c: {
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm16(m, this.getSreg(m.reg & 3));
        return 'continue';
      }
      case 0x8d: { // LEA
        const m = this.decodeModRmAddr(segOverride);
        this.setReg16(m.reg, m.off);
        return 'continue';
      }
      case 0x8e: {
        const m = this.decodeModRmAddr(segOverride);
        const sreg = m.reg & 3;
        this.setSreg(sreg, this.readRm16(m));
        if (sreg === 2) this.inhibitIrqOnce = true;
        return 'continue';
      }
      case 0x8f: { // POP r/m16
        const m = this.decodeModRmAddr(segOverride);
        if (m.reg === 0) {
          this.writeRm16(m, this.pop16());
        }
        return 'continue';
      }

      case 0x90: return 'continue'; // NOP
      case 0x98: { // CBW
        const al = this.regs.ax & 0xff;
        this.regs.ax = (al & 0x80 ? 0xff00 : 0x0000) | al;
        return 'continue';
      }
      case 0x99: { // CWD
        this.regs.dx = (this.regs.ax & 0x8000) !== 0 ? 0xffff : 0x0000;
        return 'continue';
      }
      case 0x9a: { // CALL far
        const newOff = this.fetch16();
        const newSeg = this.fetch16();
        this.push16(this.regs.cs);
        this.push16(this.regs.ip);
        this.regs.cs = newSeg;
        this.regs.ip = newOff;
        return 'continue';
      }
      case 0x9b: return 'continue'; // WAIT
      case 0x9c: this.push16(this.regs.flags); return 'continue';
      case 0x9d: this.regs.flags = ((this.pop16() & 0x0fd5) | FLAG_MASKS.BASE_8086) & 0xffff; return 'continue';
      case 0x9e: { // SAHF
        const ah = (this.regs.ax >> 8) & 0xff;
        this.regs.flags = (this.regs.flags & ~0x00d5) | (ah & 0x00d5) | FLAG_MASKS.BASE_8086;
        return 'continue';
      }
      case 0x9f: { // LAHF
        const low = (this.regs.flags & 0xd5) | FLAG_MASKS.BASE_8086;
        this.regs.ax = (this.regs.ax & 0x00ff) | (low << 8);
        return 'continue';
      }

      case 0xa0: {
        const off = this.fetch16();
        const seg = segOverride !== null ? segOverride : this.regs.ds;
        this.setReg8(0, this.readMem8(seg, off));
        return 'continue';
      }
      case 0xa1: {
        const off = this.fetch16();
        const seg = segOverride !== null ? segOverride : this.regs.ds;
        this.regs.ax = this.readMem16(seg, off);
        return 'continue';
      }
      case 0xa2: {
        const off = this.fetch16();
        const seg = segOverride !== null ? segOverride : this.regs.ds;
        this.writeMem8(seg, off, this.regs.ax & 0xff);
        return 'continue';
      }
      case 0xa3: {
        const off = this.fetch16();
        const seg = segOverride !== null ? segOverride : this.regs.ds;
        this.writeMem16(seg, off, this.regs.ax);
        return 'continue';
      }

      // String operations A4..A7, AA..AF
      case 0xa4:
      case 0xa5: { // MOVSB / MOVSW
        const isWord = op === 0xa5;
        const delta = (isWord ? 2 : 1) * (this.getFlag(FLAG_MASKS.DF) ? -1 : 1);
        const srcSeg = segOverride !== null ? segOverride : this.regs.ds;
        const count = repPrefix ? this.regs.cx : 1;
        for (let i = 0; i < count; i++) {
          if (isWord) {
            this.writeMem16(this.regs.es, this.regs.di, this.readMem16(srcSeg, this.regs.si));
          } else {
            this.writeMem8(this.regs.es, this.regs.di, this.readMem8(srcSeg, this.regs.si));
          }
          this.regs.si = (this.regs.si + delta) & 0xffff;
          this.regs.di = (this.regs.di + delta) & 0xffff;
          if (repPrefix) this.regs.cx = (this.regs.cx - 1) & 0xffff;
        }
        return 'continue';
      }

      case 0xa6:
      case 0xa7: { // CMPSB / CMPSW
        const isWord = op === 0xa7;
        const delta = (isWord ? 2 : 1) * (this.getFlag(FLAG_MASKS.DF) ? -1 : 1);
        const srcSeg = segOverride !== null ? segOverride : this.regs.ds;
        const count = repPrefix ? this.regs.cx : 1;
        for (let i = 0; i < count; i++) {
          if (isWord) {
            this.alu16(7, this.readMem16(srcSeg, this.regs.si), this.readMem16(this.regs.es, this.regs.di));
          } else {
            this.alu8(7, this.readMem8(srcSeg, this.regs.si), this.readMem8(this.regs.es, this.regs.di));
          }
          this.regs.si = (this.regs.si + delta) & 0xffff;
          this.regs.di = (this.regs.di + delta) & 0xffff;
          if (repPrefix) {
            this.regs.cx = (this.regs.cx - 1) & 0xffff;
            const zf = this.getFlag(FLAG_MASKS.ZF);
            if ((repPrefix === 'rep' && !zf) || (repPrefix === 'repne' && zf)) break;
          }
        }
        return 'continue';
      }

      case 0xa8: this.alu8(4, this.regs.ax & 0xff, this.fetch8()); return 'continue';
      case 0xa9: this.alu16(4, this.regs.ax, this.fetch16()); return 'continue';

      case 0xaa:
      case 0xab: { // STOSB / STOSW
        const isWord = op === 0xab;
        const delta = (isWord ? 2 : 1) * (this.getFlag(FLAG_MASKS.DF) ? -1 : 1);
        const count = repPrefix ? this.regs.cx : 1;
        for (let i = 0; i < count; i++) {
          if (isWord) {
            this.writeMem16(this.regs.es, this.regs.di, this.regs.ax);
          } else {
            this.writeMem8(this.regs.es, this.regs.di, this.regs.ax & 0xff);
          }
          this.regs.di = (this.regs.di + delta) & 0xffff;
          if (repPrefix) this.regs.cx = (this.regs.cx - 1) & 0xffff;
        }
        return 'continue';
      }

      case 0xac:
      case 0xad: { // LODSB / LODSW
        const isWord = op === 0xad;
        const delta = (isWord ? 2 : 1) * (this.getFlag(FLAG_MASKS.DF) ? -1 : 1);
        const srcSeg = segOverride !== null ? segOverride : this.regs.ds;
        const count = repPrefix ? this.regs.cx : 1;
        for (let i = 0; i < count; i++) {
          if (isWord) {
            this.regs.ax = this.readMem16(srcSeg, this.regs.si);
          } else {
            this.setReg8(0, this.readMem8(srcSeg, this.regs.si));
          }
          this.regs.si = (this.regs.si + delta) & 0xffff;
          if (repPrefix) this.regs.cx = (this.regs.cx - 1) & 0xffff;
        }
        return 'continue';
      }

      case 0xae:
      case 0xaf: { // SCASB / SCASW
        const isWord = op === 0xaf;
        const delta = (isWord ? 2 : 1) * (this.getFlag(FLAG_MASKS.DF) ? -1 : 1);
        const count = repPrefix ? this.regs.cx : 1;
        for (let i = 0; i < count; i++) {
          if (isWord) {
            this.alu16(7, this.regs.ax, this.readMem16(this.regs.es, this.regs.di));
          } else {
            this.alu8(7, this.regs.ax & 0xff, this.readMem8(this.regs.es, this.regs.di));
          }
          this.regs.di = (this.regs.di + delta) & 0xffff;
          if (repPrefix) {
            this.regs.cx = (this.regs.cx - 1) & 0xffff;
            const zf = this.getFlag(FLAG_MASKS.ZF);
            if ((repPrefix === 'rep' && !zf) || (repPrefix === 'repne' && zf)) break;
          }
        }
        return 'continue';
      }

      // 80186 shift/rotate imm8
      case 0xc0: {
        const m = this.decodeModRmAddr(segOverride);
        const cnt = this.fetch8() & 0x1f; // the 80186 masks the count, the 8086 (D2/D3) does not
        this.writeRm8(m, this.shift8(m.reg, this.readRm8(m), cnt));
        return 'continue';
      }
      case 0xc1: {
        const m = this.decodeModRmAddr(segOverride);
        const cnt = this.fetch8() & 0x1f; // the 80186 masks the count, the 8086 (D2/D3) does not
        this.writeRm16(m, this.shift16(m.reg, this.readRm16(m), cnt));
        return 'continue';
      }

      case 0xc2: { // RET imm16
        const popBytes = this.fetch16();
        this.regs.ip = this.pop16();
        this.regs.sp = (this.regs.sp + popBytes) & 0xffff;
        return 'continue';
      }
      case 0xc3: { // RET
        this.regs.ip = this.pop16();
        return 'continue';
      }
      case 0xc4: { // LES
        const m = this.decodeModRmAddr(segOverride);
        this.setReg16(m.reg, this.readMem16(m.seg, m.off));
        this.regs.es = this.readMem16(m.seg, (m.off + 2) & 0xffff);
        return 'continue';
      }
      case 0xc5: { // LDS
        const m = this.decodeModRmAddr(segOverride);
        this.setReg16(m.reg, this.readMem16(m.seg, m.off));
        this.regs.ds = this.readMem16(m.seg, (m.off + 2) & 0xffff);
        return 'continue';
      }
      case 0xc6: { // MOV r/m8, imm8
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm8(m, this.fetch8());
        return 'continue';
      }
      case 0xc7: { // MOV r/m16, imm16
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm16(m, this.fetch16());
        return 'continue';
      }
      case 0xc8: { // ENTER size, nestingLevel
        const frameSize = this.fetch16();
        const level = this.fetch8() & 0x1f;
        this.push16(this.regs.bp);
        const framePtr = this.regs.sp;
        if (level > 0) {
          for (let i = 1; i < level; i++) {
            this.regs.bp = (this.regs.bp - 2) & 0xffff;
            this.push16(this.readMem16(this.regs.ss, this.regs.bp));
          }
          this.push16(framePtr);
        }
        this.regs.bp = framePtr;
        this.regs.sp = (this.regs.sp - frameSize) & 0xffff;
        return 'continue';
      }
      case 0xc9: { // LEAVE
        this.regs.sp = this.regs.bp;
        this.regs.bp = this.pop16();
        return 'continue';
      }
      case 0xca: { // RETF imm16
        const popBytes = this.fetch16();
        this.regs.ip = this.pop16();
        this.regs.cs = this.pop16();
        this.regs.sp = (this.regs.sp + popBytes) & 0xffff;
        return 'continue';
      }
      case 0xcb: { // RETF
        this.regs.ip = this.pop16();
        this.regs.cs = this.pop16();
        return 'continue';
      }
      case 0xcc: return this.invokeInterrupt(3, startIp);
      case 0xcd: return this.invokeInterrupt(this.fetch8(), startIp);
      case 0xce: {
        if (this.getFlag(FLAG_MASKS.OF)) {
          return this.invokeInterrupt(4, startIp);
        }
        return 'continue';
      }
      case 0xcf: { // IRET
        this.regs.ip = this.pop16();
        this.regs.cs = this.pop16();
        this.regs.flags = ((this.pop16() & 0x0fd5) | FLAG_MASKS.BASE_8086) & 0xffff;
        return 'continue';
      }

      // Shifts D0..D3
      case 0xd0: {
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm8(m, this.shift8(m.reg, this.readRm8(m), 1));
        return 'continue';
      }
      case 0xd1: {
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm16(m, this.shift16(m.reg, this.readRm16(m), 1));
        return 'continue';
      }
      case 0xd2: {
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm8(m, this.shift8(m.reg, this.readRm8(m), this.regs.cx & 0xff));
        return 'continue';
      }
      case 0xd3: {
        const m = this.decodeModRmAddr(segOverride);
        this.writeRm16(m, this.shift16(m.reg, this.readRm16(m), this.regs.cx & 0xff));
        return 'continue';
      }

      case 0xd4: { // AAM
        const base = this.fetch8();
        if (base === 0) return this.invokeInterrupt(0, startIp);
        const al = this.regs.ax & 0xff;
        const ah = Math.floor(al / base) & 0xff;
        const rem = al % base;
        this.regs.ax = (ah << 8) | rem;
        this.setSzp8(rem);
        return 'continue';
      }
      case 0xd5: { // AAD
        const base = this.fetch8();
        const al = this.regs.ax & 0xff;
        const ah = (this.regs.ax >> 8) & 0xff;
        const res = (ah * base + al) & 0xff;
        this.regs.ax = res;
        this.setSzp8(res);
        return 'continue';
      }
      case 0xd6: { // SALC
        this.setReg8(0, this.getFlag(FLAG_MASKS.CF) ? 0xff : 0x00);
        return 'continue';
      }
      case 0xd7: { // XLATB
        const seg = segOverride !== null ? segOverride : this.regs.ds;
        const off = (this.regs.bx + (this.regs.ax & 0xff)) & 0xffff;
        this.setReg8(0, this.readMem8(seg, off));
        return 'continue';
      }

      // Loops & JCXZ
      case 0xe0: { // LOOPNZ
        const disp = sign8(this.fetch8());
        this.regs.cx = (this.regs.cx - 1) & 0xffff;
        if (this.regs.cx !== 0 && !this.getFlag(FLAG_MASKS.ZF)) {
          this.regs.ip = (this.regs.ip + disp) & 0xffff;
        }
        return 'continue';
      }
      case 0xe1: { // LOOPZ
        const disp = sign8(this.fetch8());
        this.regs.cx = (this.regs.cx - 1) & 0xffff;
        if (this.regs.cx !== 0 && this.getFlag(FLAG_MASKS.ZF)) {
          this.regs.ip = (this.regs.ip + disp) & 0xffff;
        }
        return 'continue';
      }
      case 0xe2: { // LOOP
        const disp = sign8(this.fetch8());
        this.regs.cx = (this.regs.cx - 1) & 0xffff;
        if (this.regs.cx !== 0) {
          this.regs.ip = (this.regs.ip + disp) & 0xffff;
        }
        return 'continue';
      }
      case 0xe3: { // JCXZ
        const disp = sign8(this.fetch8());
        if (this.regs.cx === 0) {
          this.regs.ip = (this.regs.ip + disp) & 0xffff;
        }
        return 'continue';
      }

      // IN / OUT
      case 0xe4: this.setReg8(0, this.portBus.readByte(this.fetch8())); return 'continue';
      case 0xe5: this.regs.ax = this.portBus.readWord(this.fetch8()); return 'continue';
      case 0xe6: this.writePort8(this.fetch8(), this.regs.ax & 0xff); return 'continue';
      case 0xe7: this.writePort16(this.fetch8(), this.regs.ax); return 'continue';
      case 0xec: this.setReg8(0, this.portBus.readByte(this.regs.dx)); return 'continue';
      case 0xed: this.regs.ax = this.portBus.readWord(this.regs.dx); return 'continue';
      case 0xee: this.writePort8(this.regs.dx, this.regs.ax & 0xff); return 'continue';
      case 0xef: this.writePort16(this.regs.dx, this.regs.ax); return 'continue';

      case 0xe8: { // CALL rel16
        const disp = sign16(this.fetch16());
        this.push16(this.regs.ip);
        this.regs.ip = (this.regs.ip + disp) & 0xffff;
        return 'continue';
      }
      case 0xe9: { // JMP rel16
        const disp = sign16(this.fetch16());
        this.regs.ip = (this.regs.ip + disp) & 0xffff;
        return 'continue';
      }
      case 0xea: { // JMP far
        const newOff = this.fetch16();
        const newSeg = this.fetch16();
        this.regs.cs = newSeg;
        this.regs.ip = newOff;
        return 'continue';
      }
      case 0xeb: { // JMP rel8
        const disp = sign8(this.fetch8());
        this.regs.ip = (this.regs.ip + disp) & 0xffff;
        return 'continue';
      }

      case 0xf4: return 'halt';
      case 0xf5: this.setFlag(FLAG_MASKS.CF, !this.getFlag(FLAG_MASKS.CF)); return 'continue';

      // Group 3 F6 (8-bit)
      case 0xf6: {
        const m = this.decodeModRmAddr(segOverride);
        const val = this.readRm8(m);
        switch (m.reg) {
          case 0:
          case 1:
            this.alu8(4, val, this.fetch8());
            return 'continue';
          case 2:
            this.writeRm8(m, (~val) & 0xff);
            return 'continue';
          case 3: { // NEG
            const res = this.alu8(5, 0, val);
            this.writeRm8(m, res);
            return 'continue';
          }
          case 4: { // MUL
            const prod = (this.regs.ax & 0xff) * val;
            this.regs.ax = prod & 0xffff;
            const ovf = (this.regs.ax >> 8) !== 0;
            this.setFlag(FLAG_MASKS.CF, ovf);
            this.setFlag(FLAG_MASKS.OF, ovf);
            return 'continue';
          }
          case 5: { // IMUL
            const prod = sign8(this.regs.ax & 0xff) * sign8(val);
            this.regs.ax = prod & 0xffff;
            const ovf = prod < -128 || prod > 127;
            this.setFlag(FLAG_MASKS.CF, ovf);
            this.setFlag(FLAG_MASKS.OF, ovf);
            return 'continue';
          }
          case 6: { // DIV
            if (val === 0) return this.invokeInterrupt(0, startIp);
            const q = Math.floor(this.regs.ax / val);
            const r = this.regs.ax % val;
            if (q > 0xff) return this.invokeInterrupt(0, startIp);
            this.regs.ax = ((r & 0xff) << 8) | (q & 0xff);
            return 'continue';
          }
          case 7: { // IDIV
            const d = sign8(val);
            if (d === 0) return this.invokeInterrupt(0, startIp);
            const num = sign16(this.regs.ax);
            const q = Math.trunc(num / d);
            const r = num % d;
            // Intel 8086 manual: the quotient range is -127..127, -128 raises INT 0.
            if (q < -127 || q > 127) return this.invokeInterrupt(0, startIp);
            this.regs.ax = ((r & 0xff) << 8) | (q & 0xff);
            return 'continue';
          }
        }
        return 'continue';
      }

      // Group 3 F7 (16-bit)
      case 0xf7: {
        const m = this.decodeModRmAddr(segOverride);
        const val = this.readRm16(m);
        switch (m.reg) {
          case 0:
          case 1:
            this.alu16(4, val, this.fetch16());
            return 'continue';
          case 2:
            this.writeRm16(m, (~val) & 0xffff);
            return 'continue';
          case 3: { // NEG
            const res = this.alu16(5, 0, val);
            this.writeRm16(m, res);
            return 'continue';
          }
          case 4: { // MUL
            const prod = this.regs.ax * val;
            this.regs.ax = prod & 0xffff;
            this.regs.dx = (prod >>> 16) & 0xffff;
            const ovf = this.regs.dx !== 0;
            this.setFlag(FLAG_MASKS.CF, ovf);
            this.setFlag(FLAG_MASKS.OF, ovf);
            return 'continue';
          }
          case 5: { // IMUL
            const prod = sign16(this.regs.ax) * sign16(val);
            this.regs.ax = prod & 0xffff;
            this.regs.dx = (prod >> 16) & 0xffff;
            const ovf = prod < -32768 || prod > 32767;
            this.setFlag(FLAG_MASKS.CF, ovf);
            this.setFlag(FLAG_MASKS.OF, ovf);
            return 'continue';
          }
          case 6: { // DIV
            if (val === 0) return this.invokeInterrupt(0, startIp);
            const num = ((this.regs.dx << 16) | this.regs.ax) >>> 0;
            const q = Math.floor(num / val);
            const r = num % val;
            if (q > 0xffff) return this.invokeInterrupt(0, startIp);
            this.regs.ax = q & 0xffff;
            this.regs.dx = r & 0xffff;
            return 'continue';
          }
          case 7: { // IDIV
            const d = sign16(val);
            if (d === 0) return this.invokeInterrupt(0, startIp);
            const num = sign16(this.regs.dx) * 65536 + (this.regs.ax & 0xffff);
            const q = Math.trunc(num / d);
            const r = num % d;
            // Intel 8086 manual: the quotient range is -32767..32767, -32768 raises INT 0.
            if (q < -32767 || q > 32767) return this.invokeInterrupt(0, startIp);
            this.regs.ax = q & 0xffff;
            this.regs.dx = r & 0xffff;
            return 'continue';
          }
        }
        return 'continue';
      }

      case 0xf8: this.setFlag(FLAG_MASKS.CF, false); return 'continue';
      case 0xf9: this.setFlag(FLAG_MASKS.CF, true); return 'continue';
      case 0xfa: this.setFlag(FLAG_MASKS.IF, false); return 'continue';
      case 0xfb: this.setFlag(FLAG_MASKS.IF, true); return 'continue';
      case 0xfc: this.setFlag(FLAG_MASKS.DF, false); return 'continue';
      case 0xfd: this.setFlag(FLAG_MASKS.DF, true); return 'continue';

      case 0xfe: {
        const m = this.decodeModRmAddr(segOverride);
        if (m.reg === 0) this.writeRm8(m, this.inc8(this.readRm8(m)));
        else if (m.reg === 1) this.writeRm8(m, this.dec8(this.readRm8(m)));
        return 'continue';
      }

      case 0xff: {
        const m = this.decodeModRmAddr(segOverride);
        switch (m.reg) {
          case 0: this.writeRm16(m, this.inc16(this.readRm16(m))); break;
          case 1: this.writeRm16(m, this.dec16(this.readRm16(m))); break;
          case 2: { // CALL near r/m16
            const target = this.readRm16(m);
            this.push16(this.regs.ip);
            this.regs.ip = target;
            break;
          }
          case 3: { // CALL far m16:16
            const newOff = this.readMem16(m.seg, m.off);
            const newSeg = this.readMem16(m.seg, (m.off + 2) & 0xffff);
            this.push16(this.regs.cs);
            this.push16(this.regs.ip);
            this.regs.cs = newSeg;
            this.regs.ip = newOff;
            break;
          }
          case 4: { // JMP near r/m16
            this.regs.ip = this.readRm16(m);
            break;
          }
          case 5: { // JMP far m16:16
            const newOff = this.readMem16(m.seg, m.off);
            const newSeg = this.readMem16(m.seg, (m.off + 2) & 0xffff);
            this.regs.cs = newSeg;
            this.regs.ip = newOff;
            break;
          }
          case 6: { // PUSH r/m16
            let v = this.readRm16(m);
            if (m.mod === 3 && m.rm === 4) v = (v - 2) & 0xffff; // PUSH SP stores the decremented SP
            this.push16(v);
            break;
          }
        }
        return 'continue';
      }

      default:
        throw new Error(`Invalid/unimplemented opcode 0x${op.toString(16).toUpperCase().padStart(2, '0')} at ${hex4(startCsFallback(this.regs.cs))}:${hex4(startIp)}`);
    }
  }

  // --- Stop-on-Condition Expression Evaluator ---

  evaluateCondition(expr: string): boolean {
    const parser = new ConditionParser(this, expr);
    const val = parser.parse();
    return val !== 0;
  }
}

function startCsFallback(cs: number): number {
  return cs & 0xffff;
}

class ConditionParser {
  private pos = 0;
  private readonly src: string;

  constructor(private readonly cpu: Cpu8086, expr: string) {
    this.src = expr;
  }

  parse(): number {
    const v = this.parseOr();
    this.skipWs();
    if (this.pos < this.src.length) {
      throw new Error(`Unexpected token '${this.src.slice(this.pos)}'`);
    }
    return v;
  }

  private skipWs(): void {
    while (this.pos < this.src.length && /\s/.test(this.src[this.pos])) {
      this.pos++;
    }
  }

  private match(tok: string): boolean {
    this.skipWs();
    if (this.src.startsWith(tok, this.pos)) {
      this.pos += tok.length;
      return true;
    }
    return false;
  }

  private parseOr(): number {
    let left = this.parseAnd();
    while (this.match('||')) {
      const right = this.parseAnd();
      left = left !== 0 || right !== 0 ? 1 : 0;
    }
    return left;
  }

  private parseAnd(): number {
    let left = this.parseBitOr();
    while (this.match('&&')) {
      const right = this.parseBitOr();
      left = left !== 0 && right !== 0 ? 1 : 0;
    }
    return left;
  }

  private parseBitOr(): number {
    let left = this.parseBitXor();
    while (true) {
      this.skipWs();
      if (this.src[this.pos] === '|' && this.src[this.pos + 1] !== '|') {
        this.pos++;
        left = left | this.parseBitXor();
      } else {
        break;
      }
    }
    return left;
  }

  private parseBitXor(): number {
    let left = this.parseBitAnd();
    while (this.match('^')) {
      left = left ^ this.parseBitAnd();
    }
    return left;
  }

  private parseBitAnd(): number {
    let left = this.parseEq();
    while (true) {
      this.skipWs();
      if (this.src[this.pos] === '&' && this.src[this.pos + 1] !== '&') {
        this.pos++;
        left = left & this.parseEq();
      } else {
        break;
      }
    }
    return left;
  }

  private parseEq(): number {
    let left = this.parseRel();
    while (true) {
      if (this.match('==')) {
        left = left === this.parseRel() ? 1 : 0;
      } else if (this.match('!=')) {
        left = left !== this.parseRel() ? 1 : 0;
      } else {
        this.skipWs();
        if (this.src[this.pos] === '=' && this.src[this.pos + 1] !== '=') {
          this.pos++;
          left = left === this.parseRel() ? 1 : 0;
        } else {
          break;
        }
      }
    }
    return left;
  }

  private parseRel(): number {
    let left = this.parseShift();
    while (true) {
      if (this.match('<=')) left = left <= this.parseShift() ? 1 : 0;
      else if (this.match('>=')) left = left >= this.parseShift() ? 1 : 0;
      else if (this.src[this.pos] === '<' && this.src[this.pos + 1] !== '<') {
        this.pos++;
        left = left < this.parseShift() ? 1 : 0;
      } else if (this.src[this.pos] === '>' && this.src[this.pos + 1] !== '>') {
        this.pos++;
        left = left > this.parseShift() ? 1 : 0;
      } else {
        break;
      }
    }
    return left;
  }

  private parseShift(): number {
    let left = this.parseAdd();
    while (true) {
      if (this.match('<<')) left = left << this.parseAdd();
      else if (this.match('>>')) left = left >> this.parseAdd();
      else break;
    }
    return left;
  }

  private parseAdd(): number {
    let left = this.parseMul();
    while (true) {
      if (this.match('+')) left = left + this.parseMul();
      else if (this.match('-')) left = left - this.parseMul();
      else break;
    }
    return left;
  }

  private parseMul(): number {
    let left = this.parseUnary();
    while (true) {
      if (this.match('*')) left = left * this.parseUnary();
      else if (this.match('/')) {
        const d = this.parseUnary();
        left = d === 0 ? 0 : Math.trunc(left / d);
      } else if (this.match('%')) {
        const d = this.parseUnary();
        left = d === 0 ? 0 : left % d;
      } else break;
    }
    return left;
  }

  private parseUnary(): number {
    if (this.match('+')) return this.parseUnary();
    if (this.match('-')) return -this.parseUnary();
    if (this.match('~')) return ~this.parseUnary();
    if (this.match('!')) return this.parseUnary() === 0 ? 1 : 0;
    return this.parsePrimary();
  }

  private parsePrimary(): number {
    this.skipWs();
    if (this.match('(')) {
      const v = this.parseOr();
      if (!this.match(')')) throw new Error('Expected )');
      return v;
    }

    // Char literal 'A'
    if (this.src[this.pos] === "'") {
      this.pos++;
      const ch = this.src.charCodeAt(this.pos++);
      if (this.src[this.pos] !== "'") throw new Error('Unterminated char literal');
      this.pos++;
      return ch & 0xff;
    }

    // Memory access: mem[...], byte[...], word[...], or [...]
    if (this.src[this.pos] === '[') {
      return this.parseMemAccess('byte');
    }

    const identMatch = /^[A-Za-z_][A-Za-z0-9_]*/.exec(this.src.slice(this.pos));
    if (identMatch) {
      const raw = identMatch[0];
      const upper = raw.toUpperCase();

      // Check hex with suffix 'h' when starting with letter e.g. FFh? Wait: identMatch only matches if starts with letter!
      // Check if followed by '[' for mem[...] / byte[...] / word[...]
      const afterPos = this.pos + raw.length;
      if ((upper === 'MEM' || upper === 'BYTE' || upper === 'WORD') && this.src[afterPos] === '[') {
        this.pos = afterPos;
        return this.parseMemAccess(upper === 'WORD' ? 'word' : 'byte');
      }

      // Check if it's a register or flag first
      const regVal = this.lookupIdent(upper);
      if (regVal !== null) {
        this.pos += raw.length;
        return regVal;
      }

      // Otherwise check hex literal starting with A-F ending in 'h'/'H', e.g. FFh, 0Ah
      if (/^[0-9A-Fa-f]+[Hh]$/.test(raw)) {
        this.pos += raw.length;
        return parseInt(raw.slice(0, -1), 16);
      }

      throw new Error(`Unknown identifier '${raw}'`);
    }

    // Numeric literals: 0x..., ...h, ...b, decimal
    const numMatch = /^(0x[0-9A-Fa-f]+|\$[0-9A-Fa-f]+|[0-9A-Fa-f]+[Hh]|[01]+[Bb]|[0-7]+[OoQq]|[0-9]+)/.exec(
      this.src.slice(this.pos),
    );
    if (numMatch) {
      const tok = numMatch[0];
      this.pos += tok.length;
      if (tok.startsWith('0x') || tok.startsWith('0X')) return parseInt(tok.slice(2), 16);
      if (tok.startsWith('$')) return parseInt(tok.slice(1), 16);
      if (tok.endsWith('h') || tok.endsWith('H')) return parseInt(tok.slice(0, -1), 16);
      if (tok.endsWith('b') || tok.endsWith('B')) return parseInt(tok.slice(0, -1), 2);
      if (tok.endsWith('o') || tok.endsWith('O') || tok.endsWith('q') || tok.endsWith('Q')) {
        return parseInt(tok.slice(0, -1), 8);
      }
      return parseInt(tok, 10);
    }

    throw new Error(`Expected expression at '${this.src.slice(this.pos)}'`);
  }

  private parseMemAccess(width: 'byte' | 'word'): number {
    if (!this.match('[')) throw new Error('Expected [');
    const closeIdx = this.src.indexOf(']', this.pos);
    if (closeIdx !== -1) {
      const inner = this.src.slice(this.pos, closeIdx).trim();
      const colonParts = inner.split(':');
      if (colonParts.length === 2) {
        const sTok = colonParts[0].trim();
        const oTok = colonParts[1].trim();
        const isPureHex = (t: string) =>
          /^[0-9A-Fa-f]+[Hh]?$/.test(t) && this.lookupIdent(t.toUpperCase()) === null;
        if (isPureHex(sTok) && isPureHex(oTok)) {
          const seg = parseInt(sTok.replace(/[Hh]$/, ''), 16) & 0xffff;
          const off = parseInt(oTok.replace(/[Hh]$/, ''), 16) & 0xffff;
          this.pos = closeIdx + 1;
          return width === 'word'
            ? this.cpu.readMem16(seg, off)
            : this.cpu.readMem8(seg, off);
        }
      }
    }
    const first = this.parseAdd();
    this.skipWs();
    if (this.match(':')) {
      const off = this.parseAdd();
      if (!this.match(']')) throw new Error('Expected ]');
      return width === 'word'
        ? this.cpu.readMem16(first & 0xffff, off & 0xffff)
        : this.cpu.readMem8(first & 0xffff, off & 0xffff);
    }
    if (!this.match(']')) throw new Error('Expected ]');
    const addr = first >>> 0;
    return width === 'word'
      ? this.cpu.readPhys16(addr)
      : this.cpu.readPhys8(addr);
  }

  private lookupIdent(upper: string): number | null {
    const r = this.cpu.regs;
    switch (upper) {
      case 'AX': return r.ax;
      case 'BX': return r.bx;
      case 'CX': return r.cx;
      case 'DX': return r.dx;
      case 'SP': return r.sp;
      case 'BP': return r.bp;
      case 'SI': return r.si;
      case 'DI': return r.di;
      case 'CS': return r.cs;
      case 'DS': return r.ds;
      case 'ES': return r.es;
      case 'SS': return r.ss;
      case 'IP': return r.ip;
      case 'FLAGS': return r.flags;
      case 'AL': return r.ax & 0xff;
      case 'AH': return (r.ax >> 8) & 0xff;
      case 'BL': return r.bx & 0xff;
      case 'BH': return (r.bx >> 8) & 0xff;
      case 'CL': return r.cx & 0xff;
      case 'CH': return (r.cx >> 8) & 0xff;
      case 'DL': return r.dx & 0xff;
      case 'DH': return (r.dx >> 8) & 0xff;
      case 'CF': return (r.flags & FLAG_MASKS.CF) !== 0 ? 1 : 0;
      case 'PF': return (r.flags & FLAG_MASKS.PF) !== 0 ? 1 : 0;
      case 'AF': return (r.flags & FLAG_MASKS.AF) !== 0 ? 1 : 0;
      case 'ZF': return (r.flags & FLAG_MASKS.ZF) !== 0 ? 1 : 0;
      case 'SF': return (r.flags & FLAG_MASKS.SF) !== 0 ? 1 : 0;
      case 'TF': return (r.flags & FLAG_MASKS.TF) !== 0 ? 1 : 0;
      case 'IF': return (r.flags & FLAG_MASKS.IF) !== 0 ? 1 : 0;
      case 'DF': return (r.flags & FLAG_MASKS.DF) !== 0 ? 1 : 0;
      case 'OF': return (r.flags & FLAG_MASKS.OF) !== 0 ? 1 : 0;
      default: return null;
    }
  }
}
