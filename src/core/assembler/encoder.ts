import { Token } from './lexer';
import { ExprContext, ExprResult, evaluateExpression } from './expr';

export type Reg8 = 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7;
export type Reg16 = 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7;
export type SegReg = 0 | 1 | 2 | 3;

const REG8_MAP: Record<string, Reg8> = {
  AL: 0, CL: 1, DL: 2, BL: 3, AH: 4, CH: 5, DH: 6, BH: 7,
};

const REG16_MAP: Record<string, Reg16> = {
  AX: 0, CX: 1, DX: 2, BX: 3, SP: 4, BP: 5, SI: 6, DI: 7,
};

const SEGREG_MAP: Record<string, SegReg> = {
  ES: 0, CS: 1, SS: 2, DS: 3,
};

const SEG_PREFIX_BYTES: Record<SegReg, number> = {
  0: 0x26, // ES
  1: 0x2e, // CS
  2: 0x36, // SS
  3: 0x3e, // DS
};

export interface MemOperand {
  kind: 'mem';
  size?: 1 | 2 | 4;
  segOverride?: SegReg;
  base?: 'BX' | 'BP';
  index?: 'SI' | 'DI';
  dispExprTokens: Token[];
  dispValue: number;
  dispResolved: boolean;
  isDirectOnly: boolean;
  symSize?: 1 | 2 | 4;
}

export type ParsedOperand =
  | { kind: 'reg8'; reg: Reg8; name: string }
  | { kind: 'reg16'; reg: Reg16; name: string }
  | { kind: 'segreg'; reg: SegReg; name: string }
  | MemOperand
  | {
      kind: 'imm';
      size?: 1 | 2 | 4;
      value: number;
      resolved: boolean;
      isRelocatableSeg: boolean;
      relocSegmentName?: string;
      tokens: Token[];
    }
  | {
      kind: 'far_ptr';
      segValue: number;
      offValue: number;
      resolved: boolean;
    };

export interface EncodeOutput {
  bytes: number[];
  relocByteOffsets: number[]; // byte offset within emitted instruction bytes where a 16-bit segment relocation sits
  error?: string;
}

function modRmByte(mod: number, reg: number, rm: number): number {
  return ((mod & 3) << 6) | ((reg & 7) << 3) | (rm & 7);
}

function lo(v: number): number {
  return v & 0xff;
}

function hi(v: number): number {
  return (v >> 8) & 0xff;
}

function s8(v: number): number {
  const x = v & 0xff;
  return x >= 0x80 ? x - 0x100 : x;
}

function s16(v: number): number {
  const x = v & 0xffff;
  return x >= 0x8000 ? x - 0x10000 : x;
}

function fitsSigned8(v: number): boolean {
  const sv = s16(v);
  return sv >= -128 && sv <= 127;
}

/** Reconstructs the operand text from its tokens for error messages. */
function formatTokens(tokens: Token[]): string {
  return tokens.map((t) => t.text).join(' ');
}

/**
 * The message when `value` does not fit in `size` bytes. emu8086 v4.08 takes -128..255 for a byte
 * and -32768..65535 for a word. NOT gives a negative number here, so it may use the full width.
 */
export function rangeError(value: number, size: 1 | 2, tokens: Token[]): string | undefined {
  const max = size === 1 ? 0xff : 0xffff;
  const hasNot = tokens.some(
    (t) => t.kind === 'tilde' || (t.kind === 'ident' && t.upper === 'NOT')
  );
  const min = hasNot ? -max - 1 : -(Math.floor(max / 2)) - 1;
  if (value >= min && value <= max) return undefined;
  return `Value is over ${size * 8} bits: ${formatTokens(tokens)}`;
}

/** Checks the address and the immediate of an instruction against the size they are encoded with. */
function operandRangeError(m: string, ops: ParsedOperand[]): string | undefined {
  for (const op of ops) {
    if (op.kind === 'mem' && m !== 'LEA') {
      // LEA wraps the address around, as the original does.
      const e = rangeError(op.dispValue, 2, op.dispExprTokens);
      if (e) return e;
    }
  }
  const first = ops[0];
  const byte =
    m === 'IN' ||
    m === 'OUT' ||
    m in SHIFT_GROUP_OP ||
    (first?.kind === 'reg8') ||
    (first?.kind === 'mem' && first.size === 1);
  for (const op of ops) {
    if (op.kind === 'imm' && !op.isRelocatableSeg && m !== 'LEA') {
      const e = rangeError(op.value, byte ? 1 : 2, op.tokens);
      if (e) return e;
    }
  }
  return undefined;
}

export function isRegisterName(upper: string): boolean {
  return upper in REG8_MAP || upper in REG16_MAP || upper in SEGREG_MAP;
}

function hasStandaloneReg(tokens: Token[]): boolean {
  let depth = 0;
  for (let idx = 0; idx < tokens.length; idx++) {
    const tok = tokens[idx];
    if (tok.kind === 'lparen' || tok.kind === 'lbracket') {
      depth++;
    } else if (tok.kind === 'rparen' || tok.kind === 'rbracket') {
      if (depth > 0) depth--;
    } else if (tok.kind === 'ident' && depth === 0 && isRegisterName(tok.upper)) {
      const prevOk = idx === 0 || tokens[idx - 1].kind === 'plus' || tokens[idx - 1].kind === 'minus';
      const nextOk =
        idx + 1 >= tokens.length || tokens[idx + 1].kind === 'plus' || tokens[idx + 1].kind === 'minus';
      if (prevOk && nextOk) return true;
    }
  }
  return false;
}

export function parseOperand(tokens: Token[], ctx: ExprContext): ParsedOperand | { error: string } {
  if (tokens.length === 0) return { error: 'Empty operand' };

  let i = 0;
  let explicitSize: 1 | 2 | 4 | undefined;
  let segOverride: SegReg | undefined;

  // Parse leading size override (`BYTE PTR`, `WORD PTR`, `DWORD PTR`, `b.`, `w.`, `d.`)
  // and segment override (`ES:`, `CS:`, `SS:`, `DS:`), in either order.
  while (i < tokens.length) {
    const t = tokens[i];
    if (
      t.kind === 'ident' &&
      (t.upper === 'BYTE' || t.upper === 'WORD' || t.upper === 'DWORD' || t.upper === 'QWORD' || t.upper === 'TBYTE') &&
      i + 1 < tokens.length
    ) {
      const next = tokens[i + 1];
      const hasPtr = next.kind === 'ident' && next.upper === 'PTR';
      const bareMem =
        next.kind === 'lbracket' ||
        (next.kind === 'ident' &&
          next.upper in SEGREG_MAP &&
          i + 2 < tokens.length &&
          tokens[i + 2].kind === 'colon');
      if (hasPtr || bareMem) {
        explicitSize = t.upper === 'BYTE' ? 1 : t.upper === 'WORD' ? 2 : 4;
        i += hasPtr ? 2 : 1;
        continue;
      }
    }
    if (
      t.kind === 'ident' &&
      (t.upper === 'B' || t.upper === 'W' || t.upper === 'D') &&
      i + 1 < tokens.length &&
      tokens[i + 1].kind === 'dot'
    ) {
      explicitSize = t.upper === 'B' ? 1 : t.upper === 'W' ? 2 : 4;
      i += 2;
      continue;
    }
    if (
      t.kind === 'ident' &&
      (t.upper === 'NEAR' || t.upper === 'SHORT' || t.upper === 'FAR') &&
      i + 1 < tokens.length &&
      tokens[i + 1].kind === 'ident' &&
      tokens[i + 1].upper === 'PTR'
    ) {
      if (t.upper === 'FAR') explicitSize = 4;
      i += 2;
      continue;
    }
    if (
      t.kind === 'ident' &&
      t.upper in SEGREG_MAP &&
      i + 1 < tokens.length &&
      tokens[i + 1].kind === 'colon'
    ) {
      segOverride = SEGREG_MAP[t.upper];
      i += 2;
      continue;
    }
    break;
  }

  const rest = tokens.slice(i);
  if (rest.length === 0) return { error: 'Incomplete operand' };

  // Single register
  if (rest.length === 1 && rest[0].kind === 'ident') {
    const u = rest[0].upper;
    if (u in REG8_MAP) return { kind: 'reg8', reg: REG8_MAP[u], name: u };
    if (u in REG16_MAP) return { kind: 'reg16', reg: REG16_MAP[u], name: u };
    if (u in SEGREG_MAP) return { kind: 'segreg', reg: SEGREG_MAP[u], name: u };
  }

  // Far pointer literal `seg:off` (e.g. `0F000h:0FFF0h`)
  if (segOverride === undefined) {
    let colonDepth = 0;
    let colonIdx = -1;
    for (let k = 0; k < rest.length; k++) {
      if (rest[k].kind === 'lparen' || rest[k].kind === 'lbracket') colonDepth++;
      else if (rest[k].kind === 'rparen' || rest[k].kind === 'rbracket') colonDepth--;
      else if (rest[k].kind === 'colon' && colonDepth === 0) {
        colonIdx = k;
        break;
      }
    }
    if (colonIdx > 0) {
      const segRes = evaluateExpression(rest.slice(0, colonIdx), ctx);
      const offRes = evaluateExpression(rest.slice(colonIdx + 1), ctx);
      return {
        kind: 'far_ptr',
        segValue: segRes.value & 0xffff,
        offValue: offRes.value & 0xffff,
        resolved: segRes.resolved && offRes.resolved,
      };
    }
  }

  // Check if operand contains memory brackets `[...]` (including `var[bx]`, `[bx][si]`, `[bx+si+4]`)
  // or bracketless register addressing (`var+si`, `bx+si`, `var+bx+4`),
  // unless `OFFSET` is present (e.g. `OFFSET t2[2]`).
  const hasOffset = rest.some((t) => t.kind === 'ident' && t.upper === 'OFFSET');
  const hasBracket = rest.some((t) => t.kind === 'lbracket');
  if (!hasOffset && (hasBracket || hasStandaloneReg(rest))) {
    let base: 'BX' | 'BP' | undefined;
    let index: 'SI' | 'DI' | undefined;
    const dispTokens: Token[] = [];
    let symSize: 1 | 2 | 4 | undefined;

    // Collect groups in order across outside and bracketed segments (`arr[bx]`, `var+si`, `[bx+si+4]`)
    let inBracket = false;
    const groups: Token[][] = [];
    let current: Token[] = [];

    for (const tok of rest) {
      if (tok.kind === 'lbracket') {
        if (inBracket) return { error: 'Nested brackets are invalid' };
        if (current.length > 0) {
          groups.push(current);
          current = [];
        }
        inBracket = true;
      } else if (tok.kind === 'rbracket') {
        if (!inBracket) return { error: 'Unmatched ]' };
        inBracket = false;
        groups.push(current);
        current = [];
      } else {
        current.push(tok);
      }
    }
    if (inBracket) return { error: 'Unclosed [' };
    if (current.length > 0) groups.push(current);

    let pendingSign: 'plus' | 'minus' | undefined;
    for (const grp of groups) {
      // Split group by top-level + and - while keeping sign on displacement terms
      let idx = 0;
      let sign: 'plus' | 'minus' = pendingSign ?? 'plus';
      pendingSign = undefined;
      while (idx < grp.length) {
        const t = grp[idx];
        if (t.kind === 'plus') {
          sign = 'plus';
          pendingSign = 'plus';
          idx++;
          continue;
        }
        if (t.kind === 'minus') {
          sign = 'minus';
          pendingSign = 'minus';
          idx++;
          continue;
        }
        pendingSign = undefined;

        // Check if this term is a bare base/index register followed by end or + or -
        const nextIsTermEnd =
          idx + 1 >= grp.length || grp[idx + 1].kind === 'plus' || grp[idx + 1].kind === 'minus';

        if (t.kind === 'ident' && nextIsTermEnd) {
          if ((t.upper === 'BX' || t.upper === 'BP') && sign === 'plus') {
            if (base) return { error: `Duplicate base register ${t.upper}` };
            base = t.upper;
            idx++;
            continue;
          }
          if ((t.upper === 'SI' || t.upper === 'DI') && sign === 'plus') {
            if (index) return { error: `Duplicate index register ${t.upper}` };
            index = t.upper;
            idx++;
            continue;
          }
          if (isRegisterName(t.upper)) {
            return { error: `Invalid index/base register '${t.upper}' in memory operand` };
          }
        }

        // Otherwise collect displacement expression up to next top-level + or -
        if (dispTokens.length > 0 || sign === 'minus') {
          dispTokens.push({
            kind: sign,
            text: sign === 'plus' ? '+' : '-',
            upper: sign === 'plus' ? '+' : '-',
            column: t.column,
          });
        }
        let depth = 0;
        while (idx < grp.length) {
          const cur = grp[idx];
          if (cur.kind === 'lparen') depth++;
          else if (cur.kind === 'rparen' && depth > 0) depth--;
          if (depth === 0 && (cur.kind === 'plus' || cur.kind === 'minus')) break;
          dispTokens.push(cur);
          idx++;
        }
      }
    }

    if (pendingSign !== undefined) {
      return { error: 'Incomplete memory operand' };
    }

    let dispValue = 0;
    let dispResolved = true;
    if (dispTokens.length > 0) {
      const exprRes = evaluateExpression(dispTokens, ctx);
      dispValue = exprRes.value;
      dispResolved = exprRes.resolved;
      if (exprRes.referencedSymbol?.kind === 'var') {
        const rs = exprRes.referencedSymbol.size;
        symSize = rs === 8 || rs === 10 ? undefined : rs; // DQ/DT have no instruction operand size
      }
    }

    return {
      kind: 'mem',
      size: explicitSize ?? symSize,
      segOverride,
      base,
      index,
      dispExprTokens: dispTokens,
      dispValue,
      dispResolved,
      isDirectOnly: !base && !index,
      symSize,
    };
  }

  // No brackets: evaluate as expression and check if it's a bare variable memory reference
  const exprRes: ExprResult = evaluateExpression(rest, ctx);
  if (exprRes.isMemoryRefCandidate && exprRes.referencedSymbol?.kind === 'var') {
    const sym = exprRes.referencedSymbol;
    const symSize = sym.size === 8 || sym.size === 10 ? undefined : sym.size; // DQ/DT: no operand size
    return {
      kind: 'mem',
      size: explicitSize ?? symSize,
      segOverride,
      dispExprTokens: rest,
      dispValue: exprRes.value,
      dispResolved: exprRes.resolved,
      isDirectOnly: true,
      symSize,
    };
  }

  // If explicit segment override or size override on an unresolved or label memory operand (e.g. `CS:var` in pass 1)
  if (segOverride !== undefined || explicitSize !== undefined) {
    return {
      kind: 'mem',
      size: explicitSize,
      segOverride,
      dispExprTokens: rest,
      dispValue: exprRes.value,
      dispResolved: exprRes.resolved,
      isDirectOnly: true,
    };
  }

  return {
    kind: 'imm',
    size: explicitSize,
    value: exprRes.value,
    resolved: exprRes.resolved,
    isRelocatableSeg: exprRes.isRelocatableSeg,
    relocSegmentName: exprRes.relocSegmentName,
    tokens: rest,
  };
}

function encodeMemModRm(
  regField: number,
  mem: MemOperand,
  isPass1: boolean
): { modrm: number; dispBytes: number[] } {
  if (!mem.base && !mem.index) {
    // Direct addressing: mod=00, rm=110 (6) + disp16
    return {
      modrm: modRmByte(0, regField, 6),
      dispBytes: [lo(mem.dispValue), hi(mem.dispValue)],
    };
  }

  let rm = 0;
  if (mem.base === 'BX' && mem.index === 'SI') rm = 0;
  else if (mem.base === 'BX' && mem.index === 'DI') rm = 1;
  else if (mem.base === 'BP' && mem.index === 'SI') rm = 2;
  else if (mem.base === 'BP' && mem.index === 'DI') rm = 3;
  else if (!mem.base && mem.index === 'SI') rm = 4;
  else if (!mem.base && mem.index === 'DI') rm = 5;
  else if (mem.base === 'BP' && !mem.index) rm = 6;
  else if (mem.base === 'BX' && !mem.index) rm = 7;

  const hasDispTokens = mem.dispExprTokens.length > 0;

  if (!mem.dispResolved && isPass1) {
    // Conservative 16-bit displacement during pass 1 for unresolved forward symbol
    return {
      modrm: modRmByte(2, regField, rm),
      dispBytes: [0, 0],
    };
  }

  const sv = s16(mem.dispValue);

  // Rule 5: [BP] with zero displacement MUST encode as mod=01, rm=110, disp8=00
  if (rm === 6 && sv === 0) {
    return {
      modrm: modRmByte(1, regField, 6),
      dispBytes: [0x00],
    };
  }

  if (!hasDispTokens || sv === 0) {
    return {
      modrm: modRmByte(0, regField, rm),
      dispBytes: [],
    };
  }

  if (sv >= -128 && sv <= 127) {
    return {
      modrm: modRmByte(1, regField, rm),
      dispBytes: [lo(sv)],
    };
  }

  return {
    modrm: modRmByte(2, regField, rm),
    dispBytes: [lo(mem.dispValue), hi(mem.dispValue)],
  };
}

function emitWithSegPrefix(mem: MemOperand | undefined, body: number[], relocOffsets: number[] = []): EncodeOutput {
  if (mem?.segOverride !== undefined) {
    return {
      bytes: [SEG_PREFIX_BYTES[mem.segOverride], ...body],
      relocByteOffsets: relocOffsets.map((o) => o + 1),
    };
  }
  return { bytes: body, relocByteOffsets: relocOffsets };
}

const ZERO_OP_MAP: Record<string, number[]> = {
  NOP: [0x90],
  HLT: [0xf4],
  RET: [0xc3],
  RETN: [0xc3],
  RETF: [0xcb],
  IRET: [0xcf],
  CLC: [0xf8],
  STC: [0xf9],
  CMC: [0xf5],
  CLD: [0xfc],
  STD: [0xfd],
  CLI: [0xfa],
  STI: [0xfb],
  CBW: [0x98],
  CWD: [0x99],
  LAHF: [0x9f],
  SAHF: [0x9e],
  PUSHF: [0x9c],
  POPF: [0x9d],
  PUSHA: [0x60],
  POPA: [0x61],
  AAA: [0x37],
  AAS: [0x3f],
  DAA: [0x27],
  DAS: [0x2f],
  WAIT: [0x9b],
  FWAIT: [0x9b],
  LOCK: [0xf0],
  INTO: [0xce],
  INT3: [0xcc],
  XLAT: [0xd7],
  XLATB: [0xd7],
  LEAVE: [0xc9],
  MOVSB: [0xa4],
  MOVSW: [0xa5],
  CMPSB: [0xa6],
  CMPSW: [0xa7],
  SCASB: [0xae],
  SCASW: [0xaf],
  LODSB: [0xac],
  LODSW: [0xad],
  STOSB: [0xaa],
  STOSW: [0xab],
  INSB: [0x6c],
  INSW: [0x6d],
  OUTSB: [0x6e],
  OUTSW: [0x6f],
  REP: [0xf3],
  REPE: [0xf3],
  REPZ: [0xf3],
  REPNE: [0xf2],
  REPNZ: [0xf2],
  SALC: [0xd6],
};

const ALU_GROUP_OP: Record<string, number> = {
  ADD: 0,
  OR: 1,
  ADC: 2,
  SBB: 3,
  AND: 4,
  SUB: 5,
  XOR: 6,
  CMP: 7,
};

const SHIFT_GROUP_OP: Record<string, number> = {
  ROL: 0,
  ROR: 1,
  RCL: 2,
  RCR: 3,
  SHL: 4,
  SAL: 4,
  SHR: 5,
  SAR: 7,
};

const JCC_OPCODE: Record<string, number> = {
  JO: 0x70,
  JNO: 0x71,
  JB: 0x72,
  JNAE: 0x72,
  JC: 0x72,
  JNB: 0x73,
  JAE: 0x73,
  JNC: 0x73,
  JE: 0x74,
  JZ: 0x74,
  JNE: 0x75,
  JNZ: 0x75,
  JBE: 0x76,
  JNA: 0x76,
  JNBE: 0x77,
  JA: 0x77,
  JS: 0x78,
  JNS: 0x79,
  JP: 0x7a,
  JPE: 0x7a,
  JNP: 0x7b,
  JPO: 0x7b,
  JL: 0x7c,
  JNGE: 0x7c,
  JNL: 0x7d,
  JGE: 0x7d,
  JLE: 0x7e,
  JNG: 0x7e,
  JNLE: 0x7f,
  JG: 0x7f,
};

export interface EncodeOptions {
  currentOffset: number;
  isPass1: boolean;
  forceWideJump?: boolean; // when Jcc or JMP expanded in previous relaxation iteration
  isCom?: boolean;
}

/** SEG x, a segment name, @DATA or @CODE (the last two also without a matching segment). */
function isSegmentValue(op: ParsedOperand): boolean {
  if (op.kind !== 'imm') return false;
  if (op.isRelocatableSeg) return true;
  return op.tokens.length === 1 && (op.tokens[0].upper === '@DATA' || op.tokens[0].upper === '@CODE');
}

export function encodeInstruction(
  mnemonicRaw: string,
  operandGroups: Token[][],
  ctx: ExprContext,
  opts: EncodeOptions
): EncodeOutput {
  const m = mnemonicRaw.toUpperCase();

  // Zero-operand instructions
  if (m in ZERO_OP_MAP && operandGroups.length === 0) {
    return { bytes: [...ZERO_OP_MAP[m]], relocByteOffsets: [] };
  }

  // AAM / AAD with optional imm8
  if (m === 'AAM' || m === 'AAD') {
    const base = m === 'AAM' ? 0xd4 : 0xd5;
    if (operandGroups.length === 0) return { bytes: [base, 0x0a], relocByteOffsets: [] };
    if (operandGroups.length === 1) {
      const r = evaluateExpression(operandGroups[0], ctx);
      return { bytes: [base, lo(r.value)], relocByteOffsets: [] };
    }
    return { bytes: [], relocByteOffsets: [], error: `${m} takes at most 1 operand` };
  }

  // RET / RETN / RETF with optional pop count
  if (m === 'RET' || m === 'RETN' || m === 'RETF') {
    if (operandGroups.length !== 1) {
      return { bytes: [], relocByteOffsets: [], error: `${m} takes 0 or 1 operand` };
    }
    const r = evaluateExpression(operandGroups[0], ctx);
    if (!opts.isPass1) {
      const e = rangeError(r.value, 2, operandGroups[0]);
      if (e) return { bytes: [], relocByteOffsets: [], error: e };
    }
    const op = m === 'RETF' ? 0xca : 0xc2;
    return { bytes: [op, lo(r.value), hi(r.value)], relocByteOffsets: [] };
  }

  // INT n
  if (m === 'INT') {
    if (operandGroups.length !== 1) return { bytes: [], relocByteOffsets: [], error: 'INT requires 1 operand' };
    const r = evaluateExpression(operandGroups[0], ctx);
    if (!opts.isPass1) {
      const e = rangeError(r.value, 1, operandGroups[0]);
      if (e) return { bytes: [], relocByteOffsets: [], error: e };
    }
    const n = r.value & 0xff;
    if (n === 3) return { bytes: [0xcc], relocByteOffsets: [] };
    return { bytes: [0xcd, n], relocByteOffsets: [] };
  }

  // ENTER imm16, imm8
  if (m === 'ENTER') {
    if (operandGroups.length !== 2) return { bytes: [], relocByteOffsets: [], error: 'ENTER requires 2 operands' };
    const s = evaluateExpression(operandGroups[0], ctx);
    const l = evaluateExpression(operandGroups[1], ctx);
    if (!opts.isPass1) {
      const e = rangeError(s.value, 2, operandGroups[0]) ?? rangeError(l.value, 1, operandGroups[1]);
      if (e) return { bytes: [], relocByteOffsets: [], error: e };
    }
    return { bytes: [0xc8, lo(s.value), hi(s.value), lo(l.value)], relocByteOffsets: [] };
  }

  // Conditional jumps (Jcc)
  if (m in JCC_OPCODE) {
    if (operandGroups.length !== 1) return { bytes: [], relocByteOffsets: [], error: `${m} requires 1 operand` };
    let targetToks = operandGroups[0];
    if (
      targetToks.length >= 2 &&
      targetToks[0].kind === 'ident' &&
      (targetToks[0].upper === 'SHORT' || targetToks[0].upper === 'NEAR')
    ) {
      targetToks = targetToks[1]?.upper === 'PTR' ? targetToks.slice(2) : targetToks.slice(1);
    }
    const target = evaluateExpression(targetToks, ctx);
    const opcode = JCC_OPCODE[m];

    if (opts.isPass1 && !target.resolved && !opts.forceWideJump) {
      return { bytes: [opcode, 0x00], relocByteOffsets: [] };
    }

    const relShort = target.value - (opts.currentOffset + 2);
    if (!opts.forceWideJump && target.resolved && relShort >= -128 && relShort <= 127) {
      return { bytes: [opcode, lo(relShort)], relocByteOffsets: [] };
    }

    // Rule 5: Auto-widen Jcc -> J!cc +3 ; JMP rel16 (5 bytes)
    const invOpcode = opcode ^ 0x01;
    const relNear = target.value - (opts.currentOffset + 5);
    return {
      bytes: [invOpcode, 0x03, 0xe9, lo(relNear), hi(relNear)],
      relocByteOffsets: [],
    };
  }

  // LOOP / LOOPE / LOOPZ / LOOPNE / LOOPNZ / JCXZ
  if (m === 'LOOP' || m === 'LOOPE' || m === 'LOOPZ' || m === 'LOOPNE' || m === 'LOOPNZ' || m === 'JCXZ') {
    if (operandGroups.length !== 1) return { bytes: [], relocByteOffsets: [], error: `${m} requires 1 operand` };
    const opMap: Record<string, number> = {
      LOOPNE: 0xe0,
      LOOPNZ: 0xe0,
      LOOPE: 0xe1,
      LOOPZ: 0xe1,
      LOOP: 0xe2,
      JCXZ: 0xe3,
    };
    const opcode = opMap[m];
    const target = evaluateExpression(operandGroups[0], ctx);
    if (opts.isPass1 && !target.resolved && !opts.forceWideJump) {
      return { bytes: [opcode, 0x00], relocByteOffsets: [] };
    }
    const rel = target.value - (opts.currentOffset + 2);
    if (opts.forceWideJump || (target.resolved && (rel < -128 || rel > 127))) {
      // Out of short range: same expansions as emu8086.exe v4.08 (<guard> +3 ; JMP rel16)
      const bytes =
        m === 'LOOP'
          ? [0x49, 0xe3, 0x03] // DEC CX ; JCXZ +3
          : m === 'JCXZ'
            ? [0x0b, 0xc9, 0x75, 0x03] // OR CX, CX ; JNE +3
            : [opcode ^ 0x01, 0x03]; // LOOPE <-> LOOPNE +3
      const relNear = target.value - (opts.currentOffset + bytes.length + 3);
      bytes.push(0xe9, lo(relNear), hi(relNear));
      return { bytes, relocByteOffsets: [] };
    }
    return { bytes: [opcode, lo(rel)], relocByteOffsets: [] };
  }

  // JMP
  if (m === 'JMP') {
    if (operandGroups.length !== 1) return { bytes: [], relocByteOffsets: [], error: 'JMP requires 1 operand' };
    const toks = operandGroups[0];
    let forceShort = false;
    let forceNear = false;
    let forceFar = false;
    let stripped = toks;
    if (stripped.length >= 1 && stripped[0].kind === 'ident') {
      const u0 = stripped[0].upper;
      if (u0 === 'SHORT') {
        forceShort = true;
        stripped = stripped[1]?.upper === 'PTR' ? stripped.slice(2) : stripped.slice(1);
      } else if (u0 === 'NEAR') {
        forceNear = true;
        stripped = stripped[1]?.upper === 'PTR' ? stripped.slice(2) : stripped.slice(1);
      } else if (u0 === 'FAR') {
        forceFar = true;
        stripped = stripped[1]?.upper === 'PTR' ? stripped.slice(2) : stripped.slice(1);
      }
    }

    const op = parseOperand(stripped, ctx);
    if ('error' in op) return { bytes: [], relocByteOffsets: [], error: op.error };

    if (op.kind === 'far_ptr') {
      return {
        bytes: [0xea, lo(op.offValue), hi(op.offValue), lo(op.segValue), hi(op.segValue)],
        relocByteOffsets: [],
      };
    }
    if (op.kind === 'reg16') {
      return { bytes: [0xff, modRmByte(3, 4, op.reg)], relocByteOffsets: [] };
    }
    if (op.kind === 'mem') {
      // Wait: if someone writes `JMP label` where label is a `label`/`proc`, parseOperand returns `imm`!
      // `op.kind === 'mem'` means brackets `[bx]` or a `var` memory pointer (`JMP DWORD PTR [bx]` / `JMP [si]`).
      const subOp = forceFar || op.size === 4 ? 5 : 4;
      const mrm = encodeMemModRm(subOp, op, opts.isPass1);
      return emitWithSegPrefix(op, [0xff, mrm.modrm, ...mrm.dispBytes]);
    }
    if (op.kind === 'imm') {
      if (opts.isPass1 && !op.resolved && !forceShort) {
        return { bytes: [0xe9, 0x00, 0x00], relocByteOffsets: [] };
      }
      const relShort = op.value - (opts.currentOffset + 2);
      if (forceShort) {
        if (op.resolved && (relShort < -128 || relShort > 127)) {
          return { bytes: [], relocByteOffsets: [], error: `JMP SHORT out of range (${relShort})` };
        }
        return { bytes: [0xeb, lo(relShort)], relocByteOffsets: [] };
      }
      if (!forceNear && !opts.forceWideJump && op.resolved && relShort >= -128 && relShort <= 127) {
        return { bytes: [0xeb, lo(relShort)], relocByteOffsets: [] };
      }
      const relNear = op.value - (opts.currentOffset + 3);
      return { bytes: [0xe9, lo(relNear), hi(relNear)], relocByteOffsets: [] };
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid JMP operand' };
  }

  // CALL
  if (m === 'CALL') {
    if (operandGroups.length !== 1) return { bytes: [], relocByteOffsets: [], error: 'CALL requires 1 operand' };
    const toks = operandGroups[0];
    let forceFar = false;
    let stripped = toks;
    if (stripped.length >= 1 && stripped[0].kind === 'ident') {
      const u0 = stripped[0].upper;
      if (u0 === 'NEAR') {
        stripped = stripped[1]?.upper === 'PTR' ? stripped.slice(2) : stripped.slice(1);
      } else if (u0 === 'FAR') {
        forceFar = true;
        stripped = stripped[1]?.upper === 'PTR' ? stripped.slice(2) : stripped.slice(1);
      }
    }
    const op = parseOperand(stripped, ctx);
    if ('error' in op) return { bytes: [], relocByteOffsets: [], error: op.error };

    if (op.kind === 'far_ptr') {
      return {
        bytes: [0x9a, lo(op.offValue), hi(op.offValue), lo(op.segValue), hi(op.segValue)],
        relocByteOffsets: [],
      };
    }
    if (op.kind === 'reg16') {
      return { bytes: [0xff, modRmByte(3, 2, op.reg)], relocByteOffsets: [] };
    }
    if (op.kind === 'mem') {
      const subOp = forceFar || op.size === 4 ? 3 : 2;
      const mrm = encodeMemModRm(subOp, op, opts.isPass1);
      return emitWithSegPrefix(op, [0xff, mrm.modrm, ...mrm.dispBytes]);
    }
    if (op.kind === 'imm') {
      const rel = op.value - (opts.currentOffset + 3);
      return { bytes: [0xe8, lo(rel), hi(rel)], relocByteOffsets: [] };
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid CALL operand' };
  }

  // Parse 1 or 2 operands for remaining instructions
  const ops: ParsedOperand[] = [];
  for (const grp of operandGroups) {
    const p = parseOperand(grp, ctx);
    if ('error' in p) return { bytes: [], relocByteOffsets: [], error: p.error };
    ops.push(p);
  }

  if (!opts.isPass1) {
    const e = operandRangeError(m, ops);
    if (e) return { bytes: [], relocByteOffsets: [], error: e };
  }

  // PUSH
  if (m === 'PUSH') {
    if (ops.length !== 1) return { bytes: [], relocByteOffsets: [], error: 'PUSH requires 1 operand' };
    const op = ops[0];
    if (op.kind === 'reg16') return { bytes: [0x50 + op.reg], relocByteOffsets: [] };
    if (op.kind === 'segreg') return { bytes: [0x06 | (op.reg << 3)], relocByteOffsets: [] };
    if (op.kind === 'mem') {
      if (op.size === 1) return { bytes: [], relocByteOffsets: [], error: 'Cannot PUSH byte operand' };
      const mrm = encodeMemModRm(6, op, opts.isPass1);
      return emitWithSegPrefix(op, [0xff, mrm.modrm, ...mrm.dispBytes]);
    }
    if (op.kind === 'imm') {
      // Rule 4: PUSH imm -> 6A ib if -128..127, else 68 iw
      if (op.isRelocatableSeg) {
        return { bytes: [0x68, lo(op.value), hi(op.value)], relocByteOffsets: [1] };
      }
      if (opts.isPass1 && !op.resolved) {
        return { bytes: [0x68, 0, 0], relocByteOffsets: [] };
      }
      if (fitsSigned8(op.value)) {
        return { bytes: [0x6a, lo(op.value)], relocByteOffsets: [] };
      }
      return { bytes: [0x68, lo(op.value), hi(op.value)], relocByteOffsets: [] };
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid PUSH operand' };
  }

  // POP
  if (m === 'POP') {
    if (ops.length !== 1) return { bytes: [], relocByteOffsets: [], error: 'POP requires 1 operand' };
    const op = ops[0];
    if (op.kind === 'reg16') return { bytes: [0x58 + op.reg], relocByteOffsets: [] };
    if (op.kind === 'segreg') {
      if (op.reg === 1) return { bytes: [], relocByteOffsets: [], error: 'Cannot POP CS' };
      return { bytes: [0x07 | (op.reg << 3)], relocByteOffsets: [] };
    }
    if (op.kind === 'mem') {
      if (op.size === 1) return { bytes: [], relocByteOffsets: [], error: 'Cannot POP byte operand' };
      const mrm = encodeMemModRm(0, op, opts.isPass1);
      return emitWithSegPrefix(op, [0x8f, mrm.modrm, ...mrm.dispBytes]);
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid POP operand' };
  }

  // INC / DEC
  if (m === 'INC' || m === 'DEC') {
    if (ops.length !== 1) return { bytes: [], relocByteOffsets: [], error: `${m} requires 1 operand` };
    const op = ops[0];
    const isDec = m === 'DEC';
    const sub = isDec ? 1 : 0;
    if (op.kind === 'reg16') {
      return { bytes: [(isDec ? 0x48 : 0x40) + op.reg], relocByteOffsets: [] };
    }
    if (op.kind === 'reg8') {
      return { bytes: [0xfe, modRmByte(3, sub, op.reg)], relocByteOffsets: [] };
    }
    if (op.kind === 'mem') {
      const sz = op.size ?? 1;
      if (sz !== 1 && sz !== 2) return { bytes: [], relocByteOffsets: [], error: `Invalid size for ${m}` };
      const mrm = encodeMemModRm(sub, op, opts.isPass1);
      return emitWithSegPrefix(op, [sz === 1 ? 0xfe : 0xff, mrm.modrm, ...mrm.dispBytes]);
    }
    return { bytes: [], relocByteOffsets: [], error: `Invalid ${m} operand` };
  }

  // Unary F6 / F7: NOT(2), NEG(3), MUL(4), IMUL(5), DIV(6), IDIV(7)
  const F6_F7_SUB: Record<string, number> = {
    NOT: 2,
    NEG: 3,
    MUL: 4,
    IMUL: 5,
    DIV: 6,
    IDIV: 7,
  };
  if (m in F6_F7_SUB && ops.length === 1) {
    const op = ops[0];
    const sub = F6_F7_SUB[m];
    if (op.kind === 'reg8') return { bytes: [0xf6, modRmByte(3, sub, op.reg)], relocByteOffsets: [] };
    if (op.kind === 'reg16') return { bytes: [0xf7, modRmByte(3, sub, op.reg)], relocByteOffsets: [] };
    if (op.kind === 'mem') {
      const sz = op.size ?? 1;
      const mrm = encodeMemModRm(sub, op, opts.isPass1);
      return emitWithSegPrefix(op, [sz === 1 ? 0xf6 : 0xf7, mrm.modrm, ...mrm.dispBytes]);
    }
    return { bytes: [], relocByteOffsets: [], error: `Invalid ${m} operand` };
  }

  // 80186 2-op / 3-op IMUL: IMUL reg16, imm  OR  IMUL reg16, rm16, imm
  if (m === 'IMUL' && (ops.length === 2 || ops.length === 3)) {
    const dest = ops[0];
    if (dest.kind !== 'reg16') return { bytes: [], relocByteOffsets: [], error: 'Multi-operand IMUL requires 16-bit register destination' };
    const src = ops.length === 2 ? dest : ops[1];
    const imm = ops.length === 2 ? ops[1] : ops[2];
    if (imm.kind !== 'imm') return { bytes: [], relocByteOffsets: [], error: 'Multi-operand IMUL requires immediate multiplier' };
    const isShort = !imm.isRelocatableSeg && imm.resolved && fitsSigned8(imm.value);
    const opcode = isShort ? 0x6b : 0x69;
    const immBytes = isShort ? [lo(imm.value)] : [lo(imm.value), hi(imm.value)];
    if (src.kind === 'reg16') {
      return { bytes: [opcode, modRmByte(3, dest.reg, src.reg), ...immBytes], relocByteOffsets: [] };
    }
    if (src.kind === 'mem') {
      const mrm = encodeMemModRm(dest.reg, src, opts.isPass1);
      return emitWithSegPrefix(src, [opcode, mrm.modrm, ...mrm.dispBytes, ...immBytes]);
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid IMUL operands' };
  }

  // BOUND reg16, mem32 (80186)
  if (m === 'BOUND') {
    if (ops.length !== 2 || ops[0].kind !== 'reg16' || ops[1].kind !== 'mem') {
      return { bytes: [], relocByteOffsets: [], error: 'BOUND requires reg16, mem' };
    }
    const mrm = encodeMemModRm(ops[0].reg, ops[1], opts.isPass1);
    return emitWithSegPrefix(ops[1], [0x62, mrm.modrm, ...mrm.dispBytes]);
  }

  // IN / OUT
  if (m === 'IN') {
    if (ops.length !== 2) return { bytes: [], relocByteOffsets: [], error: 'IN requires 2 operands' };
    const [dest, src] = ops;
    if (!((dest.kind === 'reg8' && dest.reg === 0) || (dest.kind === 'reg16' && dest.reg === 0))) {
      return { bytes: [], relocByteOffsets: [], error: 'IN destination must be AL or AX' };
    }
    const w = dest.kind === 'reg16' ? 1 : 0;
    if (src.kind === 'reg16' && src.reg === 2) {
      return { bytes: [0xec | w], relocByteOffsets: [] };
    }
    if (src.kind === 'imm') {
      return { bytes: [0xe4 | w, lo(src.value)], relocByteOffsets: [] };
    }
    return { bytes: [], relocByteOffsets: [], error: 'IN port must be DX or imm8' };
  }

  if (m === 'OUT') {
    if (ops.length !== 2) return { bytes: [], relocByteOffsets: [], error: 'OUT requires 2 operands' };
    const [dest, src] = ops;
    if (!((src.kind === 'reg8' && src.reg === 0) || (src.kind === 'reg16' && src.reg === 0))) {
      return { bytes: [], relocByteOffsets: [], error: 'OUT source must be AL or AX' };
    }
    const w = src.kind === 'reg16' ? 1 : 0;
    if (dest.kind === 'reg16' && dest.reg === 2) {
      return { bytes: [0xee | w], relocByteOffsets: [] };
    }
    if (dest.kind === 'imm') {
      return { bytes: [0xe6 | w, lo(dest.value)], relocByteOffsets: [] };
    }
    return { bytes: [], relocByteOffsets: [], error: 'OUT port must be DX or imm8' };
  }

  // LEA reg16, mem
  if (m === 'LEA') {
    if (ops.length !== 2 || ops[0].kind !== 'reg16') {
      return { bytes: [], relocByteOffsets: [], error: 'LEA requires reg16, mem' };
    }
    const dest = ops[0];
    const src = ops[1];
    if (src.kind === 'mem') {
      // Rule 5: LEA reg16, bare_var (no index/base reg) -> MOV reg16, offset var (B8+r lo hi)!
      if (src.isDirectOnly && src.segOverride === undefined) {
        return { bytes: [0xb8 + dest.reg, lo(src.dispValue), hi(src.dispValue)], relocByteOffsets: [] };
      }
      const mrm = encodeMemModRm(dest.reg, src, opts.isPass1);
      return emitWithSegPrefix(src, [0x8d, mrm.modrm, ...mrm.dispBytes]);
    }
    if (src.kind === 'imm') {
      return { bytes: [0xb8 + dest.reg, lo(src.value), hi(src.value)], relocByteOffsets: [] };
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid LEA source' };
  }

  // LDS / LES
  if (m === 'LDS' || m === 'LES') {
    if (ops.length !== 2 || ops[0].kind !== 'reg16' || ops[1].kind !== 'mem') {
      return { bytes: [], relocByteOffsets: [], error: `${m} requires reg16, mem` };
    }
    const opcode = m === 'LDS' ? 0xc5 : 0xc4;
    const mrm = encodeMemModRm(ops[0].reg, ops[1], opts.isPass1);
    return emitWithSegPrefix(ops[1], [opcode, mrm.modrm, ...mrm.dispBytes]);
  }

  // Shifts and rotates
  if (m in SHIFT_GROUP_OP) {
    if (ops.length !== 2) return { bytes: [], relocByteOffsets: [], error: `${m} requires 2 operands` };
    const [target, count] = ops;
    const sub = SHIFT_GROUP_OP[m];

    let size: 1 | 2;
    if (target.kind === 'reg8') size = 1;
    else if (target.kind === 'reg16') size = 2;
    else if (target.kind === 'mem') {
      size = target.size === 2 ? 2 : 1;
    } else {
      return { bytes: [], relocByteOffsets: [], error: `Invalid target for ${m}` };
    }
    const w = size === 2 ? 1 : 0;

    if (count.kind === 'reg8' && count.reg === 1) {
      // CL
      if (target.kind === 'reg8' || target.kind === 'reg16') {
        return { bytes: [0xd2 | w, modRmByte(3, sub, target.reg)], relocByteOffsets: [] };
      }
      const mrm = encodeMemModRm(sub, target as MemOperand, opts.isPass1);
      return emitWithSegPrefix(target as MemOperand, [0xd2 | w, mrm.modrm, ...mrm.dispBytes]);
    }

    if (count.kind === 'imm') {
      // Rule 5: Unroll multi-bit immediate shifts/rotates into sequential 1-bit D0/D1 opcodes!
      const cnt = count.resolved ? count.value & 0xff : 1;
      if (cnt === 0) return { bytes: [], relocByteOffsets: [] };
      let single: EncodeOutput;
      if (target.kind === 'reg8' || target.kind === 'reg16') {
        single = { bytes: [0xd0 | w, modRmByte(3, sub, target.reg)], relocByteOffsets: [] };
      } else {
        const mrm = encodeMemModRm(sub, target as MemOperand, opts.isPass1);
        single = emitWithSegPrefix(target as MemOperand, [0xd0 | w, mrm.modrm, ...mrm.dispBytes]);
      }
      const repeated: number[] = [];
      for (let k = 0; k < cnt; k++) repeated.push(...single.bytes);
      return { bytes: repeated, relocByteOffsets: [] };
    }

    return { bytes: [], relocByteOffsets: [], error: `${m} count must be 1, immediate, or CL` };
  }

  // XCHG
  if (m === 'XCHG') {
    if (ops.length !== 2) return { bytes: [], relocByteOffsets: [], error: 'XCHG requires 2 operands' };
    const [a, b] = ops;
    if (a.kind === 'reg16' && b.kind === 'reg16') {
      if (a.reg === 0) return { bytes: [0x90 + b.reg], relocByteOffsets: [] };
      if (b.reg === 0) return { bytes: [0x90 + a.reg], relocByteOffsets: [] };
      return { bytes: [0x87, modRmByte(3, a.reg, b.reg)], relocByteOffsets: [] };
    }
    if (a.kind === 'reg8' && b.kind === 'reg8') {
      return { bytes: [0x86, modRmByte(3, a.reg, b.reg)], relocByteOffsets: [] };
    }
    if ((a.kind === 'reg8' || a.kind === 'reg16') && b.kind === 'mem') {
      if (b.size && ((a.kind === 'reg8' && b.size !== 1) || (a.kind === 'reg16' && b.size !== 2))) {
        return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in XCHG' };
      }
      const w = a.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(a.reg, b, opts.isPass1);
      return emitWithSegPrefix(b, [0x86 | w, mrm.modrm, ...mrm.dispBytes]);
    }
    if (a.kind === 'mem' && (b.kind === 'reg8' || b.kind === 'reg16')) {
      if (a.size && ((b.kind === 'reg8' && a.size !== 1) || (b.kind === 'reg16' && a.size !== 2))) {
        return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in XCHG' };
      }
      const w = b.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(b.reg, a, opts.isPass1);
      return emitWithSegPrefix(a, [0x86 | w, mrm.modrm, ...mrm.dispBytes]);
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid XCHG operands' };
  }

  // TEST
  if (m === 'TEST') {
    if (ops.length !== 2) return { bytes: [], relocByteOffsets: [], error: 'TEST requires 2 operands' };
    const [a, b] = ops;
    if (a.kind === 'reg8' && b.kind === 'reg8') {
      return { bytes: [0x84, modRmByte(3, a.reg, b.reg)], relocByteOffsets: [] };
    }
    if (a.kind === 'reg16' && b.kind === 'reg16') {
      return { bytes: [0x85, modRmByte(3, a.reg, b.reg)], relocByteOffsets: [] };
    }
    if ((a.kind === 'reg8' || a.kind === 'reg16') && b.kind === 'mem') {
      const w = a.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(a.reg, b, opts.isPass1);
      return emitWithSegPrefix(b, [0x84 | w, mrm.modrm, ...mrm.dispBytes]);
    }
    if (a.kind === 'mem' && (b.kind === 'reg8' || b.kind === 'reg16')) {
      const w = b.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(b.reg, a, opts.isPass1);
      return emitWithSegPrefix(a, [0x84 | w, mrm.modrm, ...mrm.dispBytes]);
    }
    if (a.kind === 'reg8' && b.kind === 'imm') {
      if (a.reg === 0) return { bytes: [0xa8, lo(b.value)], relocByteOffsets: [] };
      return { bytes: [0xf6, modRmByte(3, 0, a.reg), lo(b.value)], relocByteOffsets: [] };
    }
    if (a.kind === 'reg16' && b.kind === 'imm') {
      if (a.reg === 0) return { bytes: [0xa9, lo(b.value), hi(b.value)], relocByteOffsets: [] };
      return { bytes: [0xf7, modRmByte(3, 0, a.reg), lo(b.value), hi(b.value)], relocByteOffsets: [] };
    }
    if (a.kind === 'mem' && b.kind === 'imm') {
      const sz = a.size ?? (b.value >= -128 && b.value <= 255 ? 1 : 2);
      const mrm = encodeMemModRm(0, a, opts.isPass1);
      if (sz === 1) return emitWithSegPrefix(a, [0xf6, mrm.modrm, ...mrm.dispBytes, lo(b.value)]);
      return emitWithSegPrefix(a, [0xf7, mrm.modrm, ...mrm.dispBytes, lo(b.value), hi(b.value)]);
    }
    return { bytes: [], relocByteOffsets: [], error: 'Invalid TEST operands' };
  }

  // ALU 2-operand: ADD, OR, ADC, SBB, AND, SUB, XOR, CMP
  if (m in ALU_GROUP_OP) {
    if (ops.length !== 2) return { bytes: [], relocByteOffsets: [], error: `${m} requires 2 operands` };
    const [dest, src] = ops;
    const aluOp = ALU_GROUP_OP[m];
    const baseOp = aluOp << 3;

    // Reg, Reg -> d=1 (Rule 1: reg=dest, rm=src)
    if (dest.kind === 'reg8' && src.kind === 'reg8') {
      return { bytes: [baseOp | 0x02, modRmByte(3, dest.reg, src.reg)], relocByteOffsets: [] };
    }
    if (dest.kind === 'reg16' && src.kind === 'reg16') {
      return { bytes: [baseOp | 0x03, modRmByte(3, dest.reg, src.reg)], relocByteOffsets: [] };
    }

    // Reg, Mem -> d=1
    if ((dest.kind === 'reg8' || dest.kind === 'reg16') && src.kind === 'mem') {
      if (src.size && ((dest.kind === 'reg8' && src.size !== 1) || (dest.kind === 'reg16' && src.size !== 2))) {
        return { bytes: [], relocByteOffsets: [], error: `Operand size mismatch in ${m}` };
      }
      const w = dest.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(dest.reg, src, opts.isPass1);
      return emitWithSegPrefix(src, [baseOp | 0x02 | w, mrm.modrm, ...mrm.dispBytes]);
    }

    // Mem, Reg -> d=0
    if (dest.kind === 'mem' && (src.kind === 'reg8' || src.kind === 'reg16')) {
      if (dest.size && ((src.kind === 'reg8' && dest.size !== 1) || (src.kind === 'reg16' && dest.size !== 2))) {
        return { bytes: [], relocByteOffsets: [], error: `Operand size mismatch in ${m}` };
      }
      const w = src.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(src.reg, dest, opts.isPass1);
      return emitWithSegPrefix(dest, [baseOp | w, mrm.modrm, ...mrm.dispBytes]);
    }

    // AL, imm8 -> short accumulator opcode (Rule 2)
    if (dest.kind === 'reg8' && src.kind === 'imm') {
      if (dest.reg === 0) {
        return { bytes: [baseOp | 0x04, lo(src.value)], relocByteOffsets: [] };
      }
      return { bytes: [0x80, modRmByte(3, aluOp, dest.reg), lo(src.value)], relocByteOffsets: [] };
    }

    // AX, imm16 -> short accumulator opcode (Rule 2: even ADD AX, 5 uses 05 05 00!)
    if (dest.kind === 'reg16' && src.kind === 'imm') {
      if (dest.reg === 0) {
        return {
          bytes: [baseOp | 0x05, lo(src.value), hi(src.value)],
          relocByteOffsets: src.isRelocatableSeg ? [1] : [],
        };
      }
      // Rule 3: non-AX 16-bit reg with -128 <= signedImm <= 127 -> 83 /op ib, else 81 /op iw
      if (!src.isRelocatableSeg && src.resolved && fitsSigned8(src.value)) {
        return { bytes: [0x83, modRmByte(3, aluOp, dest.reg), lo(src.value)], relocByteOffsets: [] };
      }
      return {
        bytes: [0x81, modRmByte(3, aluOp, dest.reg), lo(src.value), hi(src.value)],
        relocByteOffsets: src.isRelocatableSeg ? [2] : [],
      };
    }

    // Mem, imm
    if (dest.kind === 'mem' && src.kind === 'imm') {
      const sz: 1 | 2 =
        dest.size === 1
          ? 1
          : dest.size === 2 || src.isRelocatableSeg || src.value > 255 || src.value < -128
            ? 2
            : 1;
      const mrm = encodeMemModRm(aluOp, dest, opts.isPass1);
      if (sz === 1) {
        return emitWithSegPrefix(dest, [0x80, mrm.modrm, ...mrm.dispBytes, lo(src.value)]);
      }
      if (!src.isRelocatableSeg && src.resolved && fitsSigned8(src.value)) {
        return emitWithSegPrefix(dest, [0x83, mrm.modrm, ...mrm.dispBytes, lo(src.value)]);
      }
      const headerLen = 2 + mrm.dispBytes.length;
      return emitWithSegPrefix(
        dest,
        [0x81, mrm.modrm, ...mrm.dispBytes, lo(src.value), hi(src.value)],
        src.isRelocatableSeg ? [headerLen] : []
      );
    }

    return { bytes: [], relocByteOffsets: [], error: `Invalid operands for ${m}` };
  }

  // MOV
  if (m === 'MOV') {
    if (ops.length !== 2) return { bytes: [], relocByteOffsets: [], error: 'MOV requires 2 operands' };
    const [dest, src] = ops;

    // .COM has no relocations: emu8086.exe v4.08 emits MOV r/m16, CS for SEG x / @DATA
    if (opts.isCom && src.kind === 'imm' && isSegmentValue(src)) {
      if (dest.kind === 'reg16') {
        return { bytes: [0x8c, modRmByte(3, 1, dest.reg)], relocByteOffsets: [] };
      }
      if (dest.kind === 'mem' && dest.symSize !== 1) {
        const mrm = encodeMemModRm(1, dest, opts.isPass1);
        return emitWithSegPrefix(dest, [0x8c, mrm.modrm, ...mrm.dispBytes]);
      }
    }

    // Reg, Reg -> d=1 (Rule 1: 8A / 8B)
    if (dest.kind === 'reg8' && src.kind === 'reg8') {
      return { bytes: [0x8a, modRmByte(3, dest.reg, src.reg)], relocByteOffsets: [] };
    }
    if (dest.kind === 'reg16' && src.kind === 'reg16') {
      return { bytes: [0x8b, modRmByte(3, dest.reg, src.reg)], relocByteOffsets: [] };
    }

    // Short accumulator memory ops (Rule 2): AL/AX, [disp16] -> A0/A1; [disp16], AL/AX -> A2/A3
    if ((dest.kind === 'reg8' && dest.reg === 0) && src.kind === 'mem' && src.isDirectOnly) {
      if (src.size && src.size !== 1 && src.symSize !== 1) return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in MOV' };
      return emitWithSegPrefix(src, [0xa0, lo(src.dispValue), hi(src.dispValue)]);
    }
    if ((dest.kind === 'reg16' && dest.reg === 0) && src.kind === 'mem' && src.isDirectOnly && src.symSize !== 1) {
      if (src.size && src.size !== 2 && src.size !== 4) return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in MOV' };
      return emitWithSegPrefix(src, [0xa1, lo(src.dispValue), hi(src.dispValue)]);
    }
    if (dest.kind === 'mem' && dest.isDirectOnly && src.kind === 'reg8' && src.reg === 0) {
      if (dest.size && dest.size !== 1 && dest.symSize !== 1) return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in MOV' };
      return emitWithSegPrefix(dest, [0xa2, lo(dest.dispValue), hi(dest.dispValue)]);
    }
    if (dest.kind === 'mem' && dest.isDirectOnly && src.kind === 'reg16' && src.reg === 0 && dest.symSize !== 1) {
      if (dest.size && dest.size !== 2 && dest.size !== 4) return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in MOV' };
      return emitWithSegPrefix(dest, [0xa3, lo(dest.dispValue), hi(dest.dispValue)]);
    }

    // Reg, Mem -> 8A / 8B
    if ((dest.kind === 'reg8' || dest.kind === 'reg16') && src.kind === 'mem') {
      if (
        src.size &&
        ((dest.kind === 'reg8' && src.size !== 1 && src.symSize !== 1) ||
          (dest.kind === 'reg16' && src.size !== 2 && src.size !== 4))
      ) {
        return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in MOV' };
      }
      const w = dest.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(dest.reg, src, opts.isPass1);
      return emitWithSegPrefix(src, [0x8a | w, mrm.modrm, ...mrm.dispBytes]);
    }

    // Mem, Reg -> 88 / 89
    if (dest.kind === 'mem' && (src.kind === 'reg8' || src.kind === 'reg16')) {
      if (
        dest.size &&
        ((src.kind === 'reg8' && dest.size !== 1 && dest.symSize !== 1) ||
          (src.kind === 'reg16' && dest.size !== 2 && dest.size !== 4))
      ) {
        return { bytes: [], relocByteOffsets: [], error: 'Operand size mismatch in MOV' };
      }
      const w = src.kind === 'reg16' ? 1 : 0;
      const mrm = encodeMemModRm(src.reg, dest, opts.isPass1);
      return emitWithSegPrefix(dest, [0x88 | w, mrm.modrm, ...mrm.dispBytes]);
    }

    // Reg, Imm -> B0+r / B8+r
    if (dest.kind === 'reg8' && src.kind === 'imm') {
      return { bytes: [0xb0 + dest.reg, lo(src.value)], relocByteOffsets: [] };
    }
    if (dest.kind === 'reg16' && src.kind === 'imm') {
      return {
        bytes: [0xb8 + dest.reg, lo(src.value), hi(src.value)],
        relocByteOffsets: src.isRelocatableSeg ? [1] : [],
      };
    }

    // Mem, Imm -> C6 /0 ib / C7 /0 iw
    if (dest.kind === 'mem' && src.kind === 'imm') {
      const sz: 1 | 2 =
        dest.size === 1
          ? 1
          : dest.size === 2 || src.isRelocatableSeg || src.value > 255 || src.value < -128
            ? 2
            : 1;
      const mrm = encodeMemModRm(0, dest, opts.isPass1);
      if (sz === 1) {
        return emitWithSegPrefix(dest, [0xc6, mrm.modrm, ...mrm.dispBytes, lo(src.value)]);
      }
      const headerLen = 2 + mrm.dispBytes.length;
      return emitWithSegPrefix(
        dest,
        [0xc7, mrm.modrm, ...mrm.dispBytes, lo(src.value), hi(src.value)],
        src.isRelocatableSeg ? [headerLen] : []
      );
    }

    // Segreg, rm16 -> 8E /r
    if (dest.kind === 'segreg') {
      if (dest.reg === 1) return { bytes: [], relocByteOffsets: [], error: 'Cannot MOV into CS' };
      if (src.kind === 'reg16') {
        return { bytes: [0x8e, modRmByte(3, dest.reg, src.reg)], relocByteOffsets: [] };
      }
      if (src.kind === 'mem') {
        const mrm = encodeMemModRm(dest.reg, src, opts.isPass1);
        return emitWithSegPrefix(src, [0x8e, mrm.modrm, ...mrm.dispBytes]);
      }
      return { bytes: [], relocByteOffsets: [], error: 'Cannot load immediate directly into segment register' };
    }

    // rm16, Segreg -> 8C /r
    if (src.kind === 'segreg') {
      if (dest.kind === 'reg16') {
        return { bytes: [0x8c, modRmByte(3, src.reg, dest.reg)], relocByteOffsets: [] };
      }
      if (dest.kind === 'mem') {
        const mrm = encodeMemModRm(src.reg, dest, opts.isPass1);
        return emitWithSegPrefix(dest, [0x8c, mrm.modrm, ...mrm.dispBytes]);
      }
    }

    return { bytes: [], relocByteOffsets: [], error: 'Invalid MOV operands' };
  }

  return { bytes: [], relocByteOffsets: [], error: `Unknown or unsupported instruction '${mnemonicRaw}'` };
}

export { s8, s16 };
