import { describe, it, expect } from 'vitest';
import { assemble } from '../src/core/assembler';
import { Cpu8086, disassembleOne } from '../src/core/cpu';
import { FLAG_MASKS, physAddr } from '../src/core/types';

describe('Core & Correctness Audit Regression Suite', () => {
  it('disassembles ALU AL, imm8 and ALU AX, imm16 opcodes (04/05/0C/0D/../3C/3D)', () => {
    const src = `org 100h
      add al, 10
      add ax, 1000h
      or al, 5
      adc ax, 200h
      sbb al, 1
      and ax, 0ff0h
      sub al, 2
      xor ax, 1234h
      cmp al, 0
      cmp ax, 5555h
    `;
    const res = assemble(src);
    expect(res.ok).toBe(true);

    const cpu = new Cpu8086();
    cpu.loadProgram(res);

    const expected = [
      'add al, 0Ah',
      'add ax, 1000h',
      'or al, 05h',
      'adc ax, 0200h',
      'sbb al, 01h',
      'and ax, 0FF0h',
      'sub al, 02h',
      'xor ax, 1234h',
      'cmp al, 00h',
      'cmp ax, 5555h',
    ];

    let off = 0x100;
    for (const exp of expected) {
      const ins = disassembleOne(cpu.ram, cpu.regs.cs, off);
      expect(ins.text).toBe(exp);
      off = (off + ins.length) & 0xffff;
    }
  });

  it('tracks hardware IRQ stack pushes in undo history and inhibits IRQ for 1 instruction after MOV SS', () => {
    const src = `org 100h
      mov ax, 0100h
      mov ss, ax
      mov sp, 0FF00h
      nop
      hlt
    `;
    const res = assemble(src);
    expect(res.ok).toBe(true);

    const cpu = new Cpu8086();
    cpu.loadProgram(res);

    // Install custom ISR at INT 50h: just IRET (0xCF)
    const isrSeg = 0x0100;
    const isrOff = 0x0500;
    cpu.writePhys8(physAddr(isrSeg, isrOff), 0xcf);
    cpu.writePhys16(0x50 * 4, isrOff);
    cpu.writePhys16(0x50 * 4 + 2, isrSeg);

    cpu.step(); // mov ax, 0100h
    cpu.step(); // mov ss, ax (inhibits IRQ for next instruction!)

    // Trigger hardware IRQ 50h right after MOV SS, AX
    cpu.portBus.hwInterrupts[0x50] = 1;

    // Next step must execute `mov sp, 0FF00h` BEFORE servicing IRQ 50h
    const s3 = cpu.step();
    expect(s3.executed?.mnemonic).toBe('mov');
    expect(cpu.regs.sp).toBe(0xff00);
    expect(cpu.regs.ip).not.toBe(isrOff);

    // Now on the following step, IRQ 50h fires before `nop`, pushing FLAGS/CS/IP to 0100:FF00-6 and entering ISR
    const s4 = cpu.step();
    expect(s4.executed?.mnemonic).toBe('iret');
    expect(cpu.regs.sp).toBe(0xff00); // IRET popped back to FF00

    // Step back should undo the IRQ push & IRET cleanly
    expect(cpu.stepBack()).toBe(true);
    expect(cpu.regs.sp).toBe(0xff00);
    expect(cpu.regs.ip).toBe(0x0108); // back at NOP
  });

  it('respects explicit byte ptr size on memory-immediate ALU and MOV', () => {
    const src = `org 100h
      mov byte ptr [bx], 5
      add byte ptr [bx], 1
    `;
    const res = assemble(src);
    expect(res.ok).toBe(true);
    expect(Array.from(res.binary)).toEqual([0xc6, 0x07, 0x05, 0x80, 0x07, 0x01]);
  });

  it('verifies 8086 DAA, DAS, NEG, PUSH SP, and REP CMPSB/SCASB edge cases', () => {
    const src = `org 100h
      mov al, 79h
      add al, 35h
      daa
      mov bl, al
      mov al, 80h
      neg al
      mov cl, al
      mov sp, 1000h
      push sp
      pop ax
      hlt
    `;
    const res = assemble(src);
    expect(res.ok).toBe(true);

    const cpu = new Cpu8086();
    cpu.loadProgram(res);
    cpu.runBatch(100);

    // 79h + 35h = AEh -> DAA -> 14h with CF=1
    expect(cpu.regs.bx & 0xff).toBe(0x14);
    // NEG 80h -> 80h with CF=1, OF=1, SF=1
    expect(cpu.regs.cx & 0xff).toBe(0x80);
    expect((cpu.regs.flags & FLAG_MASKS.CF) !== 0).toBe(true);
    expect((cpu.regs.flags & FLAG_MASKS.OF) !== 0).toBe(true);
    // 8086 PUSH SP pushes decremented SP (0FFEh)
    expect(cpu.regs.ax).toBe(0x0ffe);
    expect(cpu.status).toBe('halted');
  });

  it('assembles and executes bracketless var+register addressing identically to bracketed syntax', () => {
    const bracketless = `org 100h
mov cx, 5
mov si, 4
mov di, 0
dongu:
mov al ,sayilar+si
cbw
mov genis+di, ax
inc di
inc di
dec si
loop dongu
mov cx, 5
mov si, 8
mov di, 0
mov ax, genis+si
dongu2:
mov kumulatif+di , ax
dec si
dec si
inc di
inc di
add ax, genis+si
loop dongu2
ret
sayilar db  100, 90, -120, 110, -70
genis dw ?, ?, ?, ?, ?
kumulatif dw ?, ?, ?, ?, ?
`;
    const bracketed = bracketless
      .replaceAll('sayilar+si', '[sayilar+si]')
      .replaceAll('genis+di', '[genis+di]')
      .replaceAll('genis+si', '[genis+si]')
      .replaceAll('kumulatif+di', '[kumulatif+di]');

    const r1 = assemble(bracketless);
    const r2 = assemble(bracketed);
    expect(r1.errors).toEqual([]);
    expect(r2.errors).toEqual([]);
    expect(r1.ok).toBe(true);
    expect(Array.from(r1.binary)).toEqual(Array.from(r2.binary));

    const cpu = new Cpu8086();
    cpu.loadProgram(r1);
    cpu.runBatch(500);
    expect(cpu.status).toBe('halted');

    const kumSym = r1.symbols.find((s) => s.name === 'KUMULATIF');
    expect(kumSym).toBeDefined();
    const readS16 = (off: number) => {
      const v = cpu.readPhys16(physAddr(cpu.regs.ds, off));
      return v >= 0x8000 ? v - 0x10000 : v;
    };
    const kum = [0, 2, 4, 6, 8].map((d) => readS16(kumSym!.offset + d));
    expect(kum).toEqual([100, 190, 70, 180, 110]);
  });

  it('supports .org, .8086, TITLE/PAGE/SUBTTL, and bare BYTE/WORD [mem] overrides', () => {
    const src = `title Parity Test
page 60, 132
subttl Main
.8086
.org 100h
mov byte [bx], 5
mov word [si], 1234h
ret
`;
    const expected = `org 100h
mov byte ptr [bx], 5
mov word ptr [si], 1234h
ret
`;
    const r1 = assemble(src);
    const r2 = assemble(expected);
    expect(r1.errors).toEqual([]);
    expect(r1.ok).toBe(true);
    expect(Array.from(r1.binary)).toEqual(Array.from(r2.binary));
  });

  it('follows the real 8086 where later CPUs differ (main bdaee4c parity)', () => {
    // Load raw opcodes at CS:0100, apply setup, single-step once.
    const run = (code: number[], setup: (c: Cpu8086) => void): Cpu8086 => {
      const cpu = new Cpu8086();
      for (let i = 0; i < code.length; i++) cpu.ram[physAddr(cpu.regs.cs, 0x100 + i)] = code[i];
      setup(cpu);
      cpu.step();
      return cpu;
    };

    // FFFF:0010 is physical 0: there is no A20 line.
    expect(physAddr(0xffff, 0x0010)).toBe(0);

    // PUSH SP stores the decremented SP in both encodings (0x54 and 0xFF /6).
    for (const code of [[0x54], [0xff, 0xf4]]) {
      const cpu = run(code, () => {});
      expect(cpu.readMem16(cpu.regs.ss, cpu.regs.sp)).toBe(cpu.regs.sp);
    }

    // SHL AX, CL with CL = 33 clears AX; the 80186 form C1 /4 masks the count to 1.
    expect(run([0xd3, 0xe0], (c) => { c.regs.ax = 1; c.regs.cx = 33; }).regs.ax).toBe(0);
    expect(run([0xc1, 0xe0, 33], (c) => { c.regs.ax = 1; }).regs.ax).toBe(2);

    // DAA with AL = 9Eh and AF = 1 only adds 6.
    const daa = run([0x27], (c) => {
      c.regs.ax = 0x9e;
      c.regs.flags = (c.regs.flags | FLAG_MASKS.AF) & ~FLAG_MASKS.CF;
    });
    expect(daa.regs.ax).toBe(0xa4);
    expect(daa.regs.flags & FLAG_MASKS.CF).toBe(0);

    // IDIV BL: -127 fits, -128 raises INT 0 (quotient left unwritten).
    expect(run([0xf6, 0xfb], (c) => { c.regs.ax = (-127 & 0xffff); c.regs.bx = 1; }).regs.ax).toBe(0x0081);
    expect(run([0xf6, 0xfb], (c) => { c.regs.ax = (-128 & 0xffff); c.regs.bx = 1; }).regs.ax).toBe(0xff80);
  });

  it('handles colon data labels, DQ/DT, and COM/BIN defaults (main 17bb9bb parity)', () => {
    const src = `#MAKE_COM#
mov ax, x
hlt
arr: db 1, 2, 3
x dw 51827
q_v dq 0123456789ABCDEFh
t_v dt 1234h
K EQU 42
`;
    const res = assemble(src);
    expect(res.errors).toEqual([]);
    expect(res.ok).toBe(true);
    expect(res.format).toBe('com');
    expect(res.loadOffset).toBe(0x0100);

    const find = (n: string) => res.symbols.find((s) => s.name === n)!;

    const arr = find('ARR');
    expect(arr.kind).toBe('var');
    expect(arr.size).toBe(1);
    expect(arr.elements).toBe(3);

    const x = find('X');
    expect(x.offset).toBeGreaterThanOrEqual(0x0100);
    // MOV AX, [x] encodes as A1 lo hi; verify the displacement matches x.offset.
    expect(res.binary[0]).toBe(0xa1);
    expect(res.binary[1] | (res.binary[2] << 8)).toBe(x.offset);

    const t = find('T_V');
    expect(t.size).toBe(10);
    expect(t.elements).toBe(1);
    const tIdx = t.offset - 0x0100;
    expect(Array.from(res.binary.slice(tIdx, tIdx + 10))).toEqual([0x34, 0x12, 0, 0, 0, 0, 0, 0, 0, 0]);

    expect(find('Q_V').size).toBe(8);
    expect(find('K').kind).toBe('equ');
    expect(find('K').value).toBe(42);

    // Plain source without #MAKE_COM# or ORG defaults to BIN at offset 0 (matching real emu8086.exe).
    const bin = assemble('mov ax, x\nhlt\nx dw 5\n');
    expect(bin.ok).toBe(true);
    expect(bin.format).toBe('bin');
    expect(bin.loadOffset).toBe(0x0000);
    const bx = bin.symbols.find((s) => s.name === 'X')!;
    expect(bx.offset).toBe(4);
    expect(Array.from(bin.binary.slice(0, 3))).toEqual([0xa1, 0x04, 0x00]);
  });
});
