import { Token } from './lexer';

export interface ExprSymbolInfo {
  name: string;
  kind: 'var' | 'label' | 'proc' | 'equ' | 'segment';
  offset: number;
  segmentName: string;
  segmentPara: number; // paragraph offset from image base for EXE, or loadSegment for COM/BIN
  size: 1 | 2 | 4 | 8 | 10;
  elements: number;
  value?: number;
}

export interface ExprContext {
  currentOffset: number;
  currentSegmentName: string;
  currentSegmentPara: number;
  lookupSymbol: (upperName: string) => ExprSymbolInfo | undefined;
}

export interface ExprResult {
  resolved: boolean;
  value: number;
  isRelocatableSeg: boolean;
  relocSegmentName?: string;
  referencedSymbol?: ExprSymbolInfo;
  isMemoryRefCandidate?: boolean; // true if expression is a bare var/label (or var+const) rather than OFFSET/immediate
}

export function evaluateExpression(tokens: Token[], ctx: ExprContext): ExprResult {
  if (tokens.length === 0) {
    return { resolved: false, value: 0, isRelocatableSeg: false };
  }

  let pos = 0;
  let depth = 0;
  let unresolved = false;
  let relocSegName: string | undefined;
  let refSym: ExprSymbolInfo | undefined;
  let symCount = 0;
  let hasExplicitOffset = false;
  let hasArithmeticWithConst = false;

  const peek = (): Token | undefined => tokens[pos];
  const consume = (): Token => tokens[pos++];

  function parseOr(): number {
    let left = parseXor();
    while (pos < tokens.length) {
      const t = peek()!;
      if (t.kind === 'pipe' || (t.kind === 'ident' && t.upper === 'OR')) {
        consume();
        hasArithmeticWithConst = true;
        left = left | parseXor();
      } else {
        break;
      }
    }
    return left;
  }

  function parseXor(): number {
    let left = parseAnd();
    while (pos < tokens.length) {
      const t = peek()!;
      if (t.kind === 'caret' || (t.kind === 'ident' && t.upper === 'XOR')) {
        consume();
        hasArithmeticWithConst = true;
        left = left ^ parseAnd();
      } else {
        break;
      }
    }
    return left;
  }

  function parseAnd(): number {
    let left = parseAddSub();
    while (pos < tokens.length) {
      const t = peek()!;
      if (t.kind === 'amp' || (t.kind === 'ident' && t.upper === 'AND')) {
        consume();
        hasArithmeticWithConst = true;
        left = left & parseAddSub();
      } else {
        break;
      }
    }
    return left;
  }

  function parseAddSub(): number {
    let left = parseShift();
    while (pos < tokens.length) {
      const t = peek()!;
      if (t.kind === 'plus') {
        consume();
        hasArithmeticWithConst = true;
        left = left + parseShift();
      } else if (t.kind === 'minus') {
        consume();
        hasArithmeticWithConst = true;
        left = left - parseShift();
      } else if (t.kind === 'lbracket') {
        if (depth > 128) {
          unresolved = true;
          return 0;
        }
        consume();
        hasArithmeticWithConst = true;
        depth++;
        const right = parseOr();
        depth--;
        if (peek()?.kind === 'rbracket') consume();
        else unresolved = true;
        left = left + right;
      } else {
        break;
      }
    }
    return left;
  }

  function parseShift(): number {
    let left = parseMulDiv();
    while (pos < tokens.length) {
      const t = peek()!;
      if (t.kind === 'shl' || (t.kind === 'ident' && t.upper === 'SHL')) {
        consume();
        hasArithmeticWithConst = true;
        left = left << parseMulDiv();
      } else if (t.kind === 'shr' || (t.kind === 'ident' && t.upper === 'SHR')) {
        consume();
        hasArithmeticWithConst = true;
        left = left >>> parseMulDiv();
      } else {
        break;
      }
    }
    return left;
  }

  function parseMulDiv(): number {
    let left = parseUnary();
    while (pos < tokens.length) {
      const t = peek()!;
      if (t.kind === 'star') {
        consume();
        hasArithmeticWithConst = true;
        left = left * parseUnary();
      } else if (t.kind === 'slash') {
        consume();
        hasArithmeticWithConst = true;
        const right = parseUnary();
        left = right === 0 ? 0 : Math.trunc(left / right);
      } else if (t.kind === 'percent' || (t.kind === 'ident' && t.upper === 'MOD')) {
        consume();
        hasArithmeticWithConst = true;
        const right = parseUnary();
        left = right === 0 ? 0 : left % right;
      } else {
        break;
      }
    }
    return left;
  }

  function parseUnary(): number {
    if (depth > 128) {
      unresolved = true;
      return 0;
    }
    const t = peek();
    if (!t) {
      unresolved = true;
      return 0;
    }
    if (t.kind === 'plus') {
      consume();
      depth++;
      const v = parseUnary();
      depth--;
      return v;
    }
    if (t.kind === 'minus') {
      consume();
      depth++;
      const v = -parseUnary();
      depth--;
      return v;
    }
    if (t.kind === 'tilde' || (t.kind === 'ident' && t.upper === 'NOT')) {
      consume();
      depth++;
      const v = ~parseUnary();
      depth--;
      return v;
    }
    if (t.kind === 'ident' && t.upper === 'OFFSET') {
      consume();
      hasExplicitOffset = true;
      depth++;
      const v = parseAddSub();
      depth--;
      return v;
    }
    if (t.kind === 'ident' && t.upper === 'SEG') {
      consume();
      hasExplicitOffset = true;
      const next = peek();
      if (next && next.kind === 'ident') {
        consume();
        const sym = ctx.lookupSymbol(next.upper);
        if (!sym) {
          unresolved = true;
          return 0;
        }
        relocSegName = sym.kind === 'segment' ? sym.name : sym.segmentName;
        return sym.segmentPara;
      }
      unresolved = true;
      return 0;
    }
    const nextTok = tokens[pos + 1];
    const nextIsUnaryArg =
      nextTok !== undefined &&
      nextTok.kind !== 'plus' &&
      nextTok.kind !== 'minus' &&
      nextTok.kind !== 'star' &&
      nextTok.kind !== 'slash' &&
      nextTok.kind !== 'percent' &&
      nextTok.kind !== 'amp' &&
      nextTok.kind !== 'pipe' &&
      nextTok.kind !== 'caret' &&
      nextTok.kind !== 'shl' &&
      nextTok.kind !== 'shr' &&
      nextTok.kind !== 'rparen' &&
      nextTok.kind !== 'comma' &&
      nextTok.kind !== 'rbracket' &&
      nextTok.kind !== 'eq';
    if (t.kind === 'ident' && t.upper === 'LOW' && nextIsUnaryArg && !ctx.lookupSymbol('LOW')) {
      consume();
      return parseUnary() & 0xff;
    }
    if (t.kind === 'ident' && t.upper === 'HIGH' && nextIsUnaryArg && !ctx.lookupSymbol('HIGH')) {
      consume();
      return (parseUnary() >> 8) & 0xff;
    }
    if (
      t.kind === 'ident' &&
      (t.upper === 'TYPE' || t.upper === 'SIZE' || t.upper === 'LENGTH') &&
      nextTok?.kind === 'ident' &&
      !ctx.lookupSymbol(t.upper)
    ) {
      const op = t.upper;
      consume();
      hasExplicitOffset = true;
      const next = peek();
      if (next && next.kind === 'ident') {
        consume();
        const sym = ctx.lookupSymbol(next.upper);
        if (!sym) {
          unresolved = true;
          return 0;
        }
        if (op === 'TYPE') return sym.size;
        if (op === 'LENGTH') return sym.elements;
        return sym.size * sym.elements;
      }
      unresolved = true;
      return 0;
    }
    return parsePrimary();
  }

  function parsePrimary(): number {
    const t = peek();
    if (!t) {
      unresolved = true;
      return 0;
    }

    if (t.kind === 'number') {
      consume();
      return t.numValue ?? 0;
    }

    if (t.kind === 'string') {
      consume();
      if (t.text.length === 0) return 0;
      if (t.text.length === 1) return t.text.charCodeAt(0) & 0xff;
      if (t.text.length === 2) {
        return ((t.text.charCodeAt(0) & 0xff) << 8) | (t.text.charCodeAt(1) & 0xff);
      }
      let acc = 0;
      for (let i = 0; i < Math.min(4, t.text.length); i++) {
        acc = (acc << 8) | (t.text.charCodeAt(i) & 0xff);
      }
      return acc;
    }

    if (t.kind === 'dollar') {
      consume();
      return ctx.currentOffset;
    }

    if (t.kind === 'lparen') {
      if (depth > 128) {
        unresolved = true;
        return 0;
      }
      consume();
      depth++;
      const v = parseOr();
      depth--;
      if (peek()?.kind === 'rparen') consume();
      else unresolved = true;
      return v;
    }

    if (t.kind === 'lbracket') {
      if (depth > 128) {
        unresolved = true;
        return 0;
      }
      consume();
      depth++;
      const v = parseOr();
      depth--;
      if (peek()?.kind === 'rbracket') consume();
      else unresolved = true;
      return v;
    }

    if (t.kind === 'ident') {
      consume();
      // Handle `SEGNAME:SYM` if present (only when a symbol name follows the colon)
      if (peek()?.kind === 'colon' && tokens[pos + 1]?.kind === 'ident') {
        consume();
        const nextUpper = consume().upper;
        const sym = ctx.lookupSymbol(nextUpper);
        if (sym) {
          refSym = sym;
          symCount++;
          if (sym.kind === 'segment') {
            relocSegName = sym.name;
            return sym.segmentPara;
          }
          return sym.kind === 'equ' ? (sym.value ?? 0) : sym.offset;
        }
        unresolved = true;
        return 0;
      }

      if (t.upper === '@DATA') {
        const dataSym = ctx.lookupSymbol('DATA');
        if (dataSym && dataSym.kind === 'segment') {
          relocSegName = 'DATA';
          return dataSym.segmentPara;
        }
        return ctx.currentSegmentPara;
      }
      if (t.upper === '@CODE') {
        const codeSym = ctx.lookupSymbol('CODE');
        if (codeSym && codeSym.kind === 'segment') {
          relocSegName = 'CODE';
          return codeSym.segmentPara;
        }
        return ctx.currentSegmentPara;
      }

      const sym = ctx.lookupSymbol(t.upper);
      if (!sym) {
        unresolved = true;
        return 0;
      }
      refSym = sym;
      symCount++;
      if (sym.kind === 'segment') {
        relocSegName = sym.name;
        return sym.segmentPara;
      }
      if (sym.kind === 'equ') {
        return sym.value ?? 0;
      }
      return sym.offset;
    }

    unresolved = true;
    consume();
    return 0;
  }

  const value = parseOr();
  if (pos < tokens.length) {
    unresolved = true;
  }

  const isMemoryRefCandidate =
    !hasExplicitOffset &&
    symCount === 1 &&
    refSym !== undefined &&
    refSym.kind === 'var';

  // Note: `var + 2` is still a memory reference candidate if not preceded by OFFSET;
  // however `b - a` (subtracting two labels) is a pure constant difference!
  void hasArithmeticWithConst;

  return {
    resolved: !unresolved,
    value,
    isRelocatableSeg: relocSegName !== undefined,
    relocSegmentName: relocSegName,
    referencedSymbol: refSym,
    isMemoryRefCandidate,
  };
}
