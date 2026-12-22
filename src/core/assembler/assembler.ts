import {
  AssemblerError,
  AssemblerResult,
  BinfConfig,
  ExeRelocation,
  ListingEntry,
  OutputFormat,
  RegisterState,
  SymbolEntry,
  hex2,
  hex4,
  physAddr,
} from '../types';
import { PreprocessedLine, preprocess } from './preprocessor';
import { Token, splitTopLevelCommas, stripComments, tokenize } from './lexer';
import { ExprContext, ExprSymbolInfo, evaluateExpression } from './expr';
import { encodeInstruction, isRegisterName, rangeError } from './encoder';

interface SegmentState {
  name: string;
  isStack: boolean;
  paraOffset: number; // paragraph offset from codeImage start (EXE) or loadSegment (COM/BIN)
  baseOrg: number;
  currentOffset: number;
  bytes: number[];
}

interface ParsedDataItem {
  size: 1 | 2 | 4;
  tokens: Token[];
}

const DATA_DIRECTIVE_SIZE: Record<string, 1 | 2 | 4 | 8 | 10> = {
  DB: 1,
  DW: 2,
  DD: 4,
  DQ: 8,
  DT: 10,
};

const PREFIX_BYTE_MAP: Record<string, number> = {
  ES: 0x26,
  CS: 0x2e,
  SS: 0x36,
  DS: 0x3e,
  LOCK: 0xf0,
  REPNE: 0xf2,
  REPNZ: 0xf2,
  REP: 0xf3,
  REPE: 0xf3,
  REPZ: 0xf3,
};

function expandDupTokens(
  tokens: Token[],
  size: 1 | 2 | 4 | 8 | 10,
  ctx: ExprContext,
  isPass1: boolean
): { bytes: number[]; count: number; error?: string } {
  const groups = splitTopLevelCommas(tokens);
  const out: number[] = [];

  for (const grp of groups) {
    if (grp.length === 0) continue;

    // Check for `<count> DUP ( <inner> )`
    let dupIdx = -1;
    let depth = 0;
    for (let i = 0; i < grp.length; i++) {
      if (grp[i].kind === 'lparen' || grp[i].kind === 'lbracket') depth++;
      else if ((grp[i].kind === 'rparen' || grp[i].kind === 'rbracket') && depth > 0) depth--;
      else if (depth === 0 && grp[i].kind === 'ident' && grp[i].upper === 'DUP') {
        dupIdx = i;
        break;
      }
    }

    if (dupIdx > 0) {
      const countRes = evaluateExpression(grp.slice(0, dupIdx), ctx);
      const count = countRes.resolved ? Math.max(0, countRes.value) : isPass1 ? 1 : 0;
      if (!countRes.resolved && !isPass1) {
        return { bytes: [], count: 0, error: 'Unresolved DUP count' };
      }
      const rest = grp.slice(dupIdx + 1);
      if (rest.length < 2 || rest[0].kind !== 'lparen' || rest[rest.length - 1].kind !== 'rparen') {
        return { bytes: [], count: 0, error: 'DUP requires parentheses (...)' };
      }
      const inner = rest.slice(1, -1);
      const innerExpanded = expandDupTokens(inner, size, ctx, isPass1);
      if (innerExpanded.error) return innerExpanded;
      if (count * innerExpanded.bytes.length + out.length > 0x110000) {
        return { bytes: [], count: 0, error: 'DUP allocation exceeds 1MB limit' };
      }
      for (let c = 0; c < count; c++) {
        out.push(...innerExpanded.bytes);
      }
      continue;
    }

    // Single `?` -> zero-initialized `size` bytes
    if (grp.length === 1 && grp[0].kind === 'question') {
      for (let b = 0; b < size; b++) out.push(0);
      continue;
    }

    // String literal inside DB -> raw ASCII bytes
    if (size === 1 && grp.length === 1 && grp[0].kind === 'string') {
      const str = grp[0].text;
      for (let k = 0; k < str.length; k++) {
        out.push(str.charCodeAt(k) & 0xff);
      }
      continue;
    }

    // Expression
    const exprRes = evaluateExpression(grp, ctx);
    if (!exprRes.resolved && !isPass1) {
      return { bytes: [], count: 0, error: `Unresolved data expression '${grp.map((t) => t.text).join(' ')}'` };
    }
    const val = exprRes.value;
    // DB takes 0FFFFh as -1, unlike an instruction: the original does too.
    const signExtended = size === 1 && val >= 0xff80 && val <= 0xffff;
    if (size <= 2 && !isPass1 && !signExtended) {
      const e = rangeError(val, size as 1 | 2, grp);
      if (e) return { bytes: [], count: 0, error: e };
    }
    // Emit `size` little-endian bytes; bytes past the low 8 sign-extend (emu8086).
    const u = BigInt.asUintN(64, BigInt(Math.trunc(val)));
    for (let byteIdx = 0; byteIdx < size; byteIdx++) {
      out.push(byteIdx < 8 ? Number((u >> BigInt(8 * byteIdx)) & 0xffn) : val < 0 ? 0xff : 0x00);
    }
  }

  return { bytes: out, count: Math.max(1, Math.floor(out.length / size)) };
}

function formatListingText(
  entries: ListingEntry[],
  programName: string | undefined,
  format: OutputFormat,
  binary: Uint8Array,
  relocs: ExeRelocation[]
): string {
  const lines: string[] = [];
  const label = `${programName ?? 'noname'}.${format}_`;
  lines.push('EMU8086 GENERATED LISTING. MACHINE CODE <- SOURCE.');
  lines.push(' ');
  lines.push(`${label} -- emu8086 assembler version: 4.08  `);
  lines.push(' ');
  lines.push('===================================================================================================');
  lines.push('[LINE]     LOC: MACHINE CODE                          SOURCE');
  lines.push('===================================================================================================');
  lines.push(' ');

  for (const e of entries) {
    const lineTag = `[${String(e.line).padStart(4, ' ')}]`;
    const cleanSrc = stripComments(e.source).trim();
    const hasLoc = e.bytes.length > 0 || /^[A-Za-z_@?][A-Za-z0-9_@$?]*\s*:/.test(cleanSrc);
    const locTag = hasLoc ? `${hex4(e.offset).padStart(8, ' ')}:` : '        :';

    if (e.bytes.length === 0) {
      lines.push(`${lineTag} ${locTag} ${''.padEnd(38, ' ')}${e.source}`);
      continue;
    }

    const firstChunk = e.bytes.slice(0, 12).map(hex2).join(' ');
    lines.push(`${lineTag} ${locTag} ${firstChunk.padEnd(38, ' ')}${e.source}`);

    for (let off = 12; off < e.bytes.length; off += 12) {
      const chunk = e.bytes.slice(off, off + 12).map(hex2).join(' ');
      lines.push(`${''.padEnd(16, ' ')}${chunk}`);
    }
  }

  if (format === 'exe' && binary.length >= 0x200) {
    lines.push(' ');
    lines.push('===================================================================================================');
    lines.push(' ');
    lines.push('EXE HEADER - bytes from 0000 to 01FF inclusive.');
    lines.push(' ');
    const headerEnd = Math.min(binary.length, 0x1c + relocs.length * 4);
    for (let i = 0; i < headerEnd; i++) {
      lines.push(`${hex4(i)}: ${hex2(binary[i])}`);
    }
    if (headerEnd < 0x200) {
      lines.push(`${hex4(headerEnd)} to 01FF  -   reserved relocation area  (00)`);
    }
  }

  lines.push(' ');
  lines.push('===================================================================================================');
  return lines.join('\n');
}

function formatSymbolText(symbols: SymbolEntry[], programName: string | undefined, format: OutputFormat): string {
  const label = `${programName ?? 'noname'}.${format}_`;
  const lines: string[] = [];
  lines.push(`< THE SYMBOL TABLE >  ${label}  --  emu8086 assembler version: 4.08 `);
  lines.push('===================================================================================================');
  lines.push('Name                     \tOffset    \tSize      \tType      \tSegment   ');
  lines.push('===================================================================================================');

  for (const sym of symbols) {
    const nameCol = sym.name.padEnd(25, ' ');
    let offCol = hex4(sym.offset).padStart(5, '0');
    let sizeCol = String(sym.size);
    let typeCol = sym.kind.toUpperCase();
    let segCol = sym.segmentName || '(NOSEG)';

    if (sym.kind === 'segment') {
      offCol = hex4(sym.segment).padStart(5, '0');
      sizeCol = '-5';
      typeCol = 'SEGMENT';
      segCol = '(ITSELF)';
    } else if (sym.kind === 'label' || sym.kind === 'proc') {
      sizeCol = sym.kind === 'proc' ? '-2' : '-1';
      typeCol = sym.kind === 'proc' ? 'NEAR' : 'LABEL';
    } else if (sym.kind === 'equ') {
      offCol = hex4(sym.value ?? 0).padStart(5, '0');
      sizeCol = '0';
      typeCol = 'NUMBER';
    } else if (sym.kind === 'var') {
      sizeCol = String(sym.size);
      typeCol = 'VAR';
    }

    lines.push(
      `${nameCol}\t${offCol.padEnd(10, ' ')}\t${sizeCol.padEnd(10, ' ')}\t${typeCol.padEnd(10, ' ')}\t${segCol.padEnd(10, ' ')}`
    );
  }

  lines.push('===================================================================================================');
  lines.push('< END >');
  return lines.join('\n');
}

interface LineLayoutState {
  wideJump: boolean;
}

export function assemble(source: string): AssemblerResult {
  const prep = preprocess(source);
  const errors: AssemblerError[] = prep.errors.map((e) => ({
    line: e.line,
    message: e.message,
    severity: e.severity,
  }));

  // Track symbol table across relaxation passes
  const symbolsMap = new Map<string, ExprSymbolInfo & { line: number; elements: number }>();
  const symbolOrder: string[] = [];

  function registerSymbol(info: ExprSymbolInfo & { line: number; elements: number }): void {
    const key = info.name.toUpperCase();
    if (!symbolsMap.has(key)) symbolOrder.push(key);
    symbolsMap.set(key, info);
  }

  // Determine format:
  // #make_exe# or explicit SEGMENT/ENDS or .DATA/.STACK -> exe
  // #make_boot# -> boot
  // #make_bin# -> bin
  // default -> com
  let hasMultipleOrNamedSegments = false;
  let hasStackSegment = false;
  let hasOrgDirective = false;
  for (const pl of prep.lines) {
    if (!pl.clean) continue;
    const upper = pl.clean.toUpperCase();
    if (/^(?:[A-Za-z_@?][A-Za-z0-9_@$?]*\s+SEGMENT\b|SEGMENT\s+[A-Za-z_@?]|\.STACK\b|\.MODEL\b)/i.test(upper)) {
      hasMultipleOrNamedSegments = true;
      if (/\bSTACK\b/i.test(upper)) hasStackSegment = true;
    }
    if (/^\.?ORG\b/i.test(upper.trimStart())) {
      hasOrgDirective = true;
    }
  }

  let format: OutputFormat = prep.directives.requestedFormat ?? 'com';
  if (!prep.directives.requestedFormat) {
    if (hasMultipleOrNamedSegments || hasStackSegment) {
      format = 'exe';
    } else if (hasOrgDirective) {
      format = 'com';
    } else {
      // No ORG and no segments: emu8086.exe v4.08 produces a flat BIN at offset 0.
      format = 'bin';
    }
  }

  const lineStates: LineLayoutState[] = prep.lines.map(() => ({ wideJump: false }));

  // Pass runner: executes one full pass over preprocessed lines.
  // Returns emitted segments, relocations, listing, entry point, and whether any line size changed.
  interface PassOutput {
    segments: SegmentState[];
    segmentOrder: string[];
    relocations: Array<{ segName: string; offset: number }>;
    listing: ListingEntry[];
    entrySegName: string;
    entryOffset: number;
    firstUserOrg?: number;
    codeStartPhys: number;
    sizeChanged: boolean;
    passErrors: AssemblerError[];
  }

  const prevLineSizes = new Array<number>(prep.lines.length).fill(-1);

  function runPass(isPass1: boolean): PassOutput {
    const segmentsMap = new Map<string, SegmentState>();
    const segmentOrder: string[] = [];
    const relocations: Array<{ segName: string; offset: number }> = [];
    const listing: ListingEntry[] = [];
    const passErrors: AssemblerError[] = [];

    let defaultRadix: 2 | 8 | 10 | 16 = 10;
    let currentSegName = '(NOSEG)';
    let firstUserOrg: number | undefined;
    let entryLabel: string | undefined;
    let stopAssembly = false;

    function ensureSegment(name: string, isStack = false): SegmentState {
      const key = name.toUpperCase();
      let seg = segmentsMap.get(key);
      if (!seg) {
        // A .COM program's unnamed segment starts at 0x0100 (the PSP), like emu8086.exe.
        const defaultOrg = format === 'com' && key === '(NOSEG)' ? 0x0100 : 0;
        seg = {
          name: key,
          isStack,
          paraOffset: 0,
          baseOrg: defaultOrg,
          currentOffset: defaultOrg,
          bytes: [],
        };
        segmentsMap.set(key, seg);
        segmentOrder.push(key);
      } else if (isStack) {
        seg.isStack = true;
      }
      return seg;
    }

    // Initialize segment paragraph offsets from previous pass if available
    if (format === 'exe') {
      let curPara = 0;
      for (const sKey of symbolOrder) {
        const sym = symbolsMap.get(sKey);
        if (sym && sym.kind === 'segment') {
          sym.segmentPara = curPara;
        }
      }
    }

    // Track actual segment para sizes during layout after pass
    let activeSeg = ensureSegment('(NOSEG)', false);
    if (!symbolsMap.has('(NOSEG)')) {
      // not registered in user symbols unless named
    }

    let sizeChanged = false;
    let activeProcName: string | null = null;
    const textEqus = new Map<string, Token[]>();

    for (let li = 0; li < prep.lines.length; li++) {
      const pl = prep.lines[li];
      if (stopAssembly) break;

      const startOffset = activeSeg.currentOffset;
      const emittedBytes: number[] = [];

      const recordListing = (bytes: number[]) => {
        if (!pl.fromInclude || pl.fromMacro) {
          // Include user lines and macro expansions tied to user line
          if (!pl.fromInclude || (pl.fromMacro && pl.lineNum > 0)) {
            listing.push({
              line: pl.lineNum,
              segment: activeSeg.paraOffset,
              offset: startOffset,
              physAddr: physAddr(activeSeg.paraOffset, startOffset),
              bytes: [...bytes],
              source: pl.fromMacro ? `  ${pl.clean}` : pl.source,
            });
          }
        }
      };

      if (!pl.clean) {
        recordListing([]);
        continue;
      }

      const rawTokens = tokenize(pl.clean, defaultRadix);
      if (rawTokens.length === 0) {
        recordListing([]);
        continue;
      }
      const isEquDef =
        rawTokens.length >= 3 &&
        rawTokens[0].kind === 'ident' &&
        ((rawTokens[1].kind === 'ident' && rawTokens[1].upper === 'EQU') || rawTokens[1].kind === 'eq');
      const tokens: Token[] = [];
      for (let idx = 0; idx < rawTokens.length; idx++) {
        const tok = rawTokens[idx];
        if (isEquDef && idx === 0) {
          tokens.push(tok);
          continue;
        }
        if (tok.kind === 'ident') {
          const repl = textEqus.get(tok.upper);
          if (repl) {
            tokens.push(...repl);
            continue;
          }
        }
        tokens.push(tok);
      }

      // Build ExprContext
      const ctx: ExprContext = {
        currentOffset: activeSeg.currentOffset,
        currentSegmentName: activeSeg.name,
        currentSegmentPara: activeSeg.paraOffset,
        lookupSymbol: (uName) => symbolsMap.get(uName),
      };

      let cursor = 0;

      // 1. Handle .RADIX <2|8|10|16>
      if (tokens[0].kind === 'dot' && tokens[1]?.upper === 'RADIX') {
        const r = evaluateExpression(tokens.slice(2), ctx).value;
        if (r === 2 || r === 8 || r === 10 || r === 16) defaultRadix = r;
        else passErrors.push({ line: pl.lineNum, message: `Invalid .RADIX ${r}`, severity: 'error' });
        recordListing([]);
        continue;
      }

      // 2. Simplified segment & CPU/org dot-directives (.MODEL, .STACK, .DATA, .CODE, .STARTUP, .EXIT, .8086/.186/.286/.386)
      if (tokens[0].kind === 'dot' && (tokens[1]?.kind === 'ident' || tokens[1]?.kind === 'number')) {
        const dir = tokens[1].upper;
        if (
          dir === 'MODEL' ||
          dir === '8086' ||
          dir === '186' ||
          dir === '286' ||
          dir === '386' ||
          dir === '486' ||
          dir === '586' ||
          dir === 'SALL' ||
          dir === 'LALL' ||
          dir === 'XALL'
        ) {
          recordListing([]);
          continue;
        }
        if (dir === 'DATA') {
          if (format !== 'exe') {
            const targetOff = symbolsMap.get('CODE')?.offset ?? startOffset + 2;
            const rel = (targetOff - (startOffset + 2)) & 0xff;
            activeSeg.bytes.push(0xeb, rel);
            activeSeg.currentOffset += 2;
            emittedBytes.push(0xeb, rel);
            recordListing(emittedBytes);
            continue;
          }
          activeSeg = ensureSegment('DATA', false);
          currentSegName = 'DATA';
          registerSymbol({
            name: 'DATA',
            kind: 'segment',
            offset: 0,
            segmentName: 'DATA',
            segmentPara: symbolsMap.get('DATA')?.segmentPara ?? 0,
            size: 2,
            elements: 1,
            line: pl.lineNum,
          });
          recordListing([]);
          continue;
        }
        if (dir === 'CODE') {
          if (format !== 'exe') {
            registerSymbol({
              name: 'CODE',
              kind: 'label',
              offset: activeSeg.currentOffset,
              segmentName: activeSeg.name,
              segmentPara: activeSeg.paraOffset,
              size: 1,
              elements: 1,
              line: pl.lineNum,
            });
            recordListing([]);
            continue;
          }
          const segName = tokens[2]?.kind === 'ident' ? tokens[2].upper : 'CODE';
          activeSeg = ensureSegment(segName, false);
          currentSegName = segName;
          registerSymbol({
            name: segName,
            kind: 'segment',
            offset: 0,
            segmentName: segName,
            segmentPara: symbolsMap.get(segName)?.segmentPara ?? 0,
            size: 2,
            elements: 1,
            line: pl.lineNum,
          });
          recordListing([]);
          continue;
        }
        if (dir === 'STACK') {
          activeSeg = ensureSegment('STACK', true);
          currentSegName = 'STACK';
          const stackBytes = tokens.length > 2 ? evaluateExpression(tokens.slice(2), ctx).value : 256;
          const cnt = Math.max(2, stackBytes);
          // emu8086.exe v4.08 fills .STACK space with 'T'
          for (let k = 0; k < cnt; k++) {
            activeSeg.bytes.push(0x54);
            emittedBytes.push(0x54);
          }
          activeSeg.currentOffset += cnt;
          registerSymbol({
            name: 'STACK',
            kind: 'segment',
            offset: 0,
            segmentName: 'STACK',
            segmentPara: symbolsMap.get('STACK')?.segmentPara ?? 0,
            size: 2,
            elements: 1,
            line: pl.lineNum,
          });
          recordListing(emittedBytes);
          continue;
        }
        if (dir === 'STARTUP') {
          // If DATA segment exists, load DS = DATA
          if (symbolsMap.has('DATA')) {
            const dataSym = symbolsMap.get('DATA')!;
            const b = [0xb8, dataSym.segmentPara & 0xff, (dataSym.segmentPara >> 8) & 0xff, 0x8e, 0xd8];
            relocations.push({ segName: activeSeg.name, offset: activeSeg.currentOffset + 1 });
            activeSeg.bytes.push(...b);
            activeSeg.currentOffset += b.length;
            emittedBytes.push(...b);
          }
          recordListing(emittedBytes);
          continue;
        }
        if (dir === 'EXIT') {
          const code = tokens.length > 2 ? evaluateExpression(tokens.slice(2), ctx).value & 0xff : 0x00;
          const b = [0xb8, code, 0x4c, 0xcd, 0x21];
          activeSeg.bytes.push(...b);
          activeSeg.currentOffset += b.length;
          emittedBytes.push(...b);
          recordListing(emittedBytes);
          continue;
        }
      }

      // 3. ASSUME / TITLE / PAGE / SUBTTL / EVEN / ALIGN
      if (
        tokens[0].kind === 'ident' &&
        (tokens[0].upper === 'ASSUME' ||
          ((tokens[0].upper === 'TITLE' || tokens[0].upper === 'PAGE' || tokens[0].upper === 'SUBTTL') &&
            !(
              tokens[1] &&
              (tokens[1].kind === 'colon' ||
                tokens[1].upper in DATA_DIRECTIVE_SIZE ||
                tokens[1].upper === 'EQU' ||
                tokens[1].kind === 'eq' ||
                tokens[1].upper === 'PROC' ||
                tokens[1].upper === 'SEGMENT')
            )))
      ) {
        recordListing([]);
        continue;
      }

      if (tokens[0].kind === 'ident' && tokens[0].upper === 'EVEN') {
        if ((activeSeg.currentOffset & 1) !== 0) {
          activeSeg.bytes.push(0x90);
          activeSeg.currentOffset += 1;
          emittedBytes.push(0x90);
        }
        recordListing(emittedBytes);
        continue;
      }

      if (tokens[0].kind === 'ident' && tokens[0].upper === 'ALIGN') {
        const alignVal = tokens.length > 1 ? evaluateExpression(tokens.slice(1), ctx).value : 2;
        if (alignVal > 1 && alignVal <= 0x8000) {
          while (activeSeg.currentOffset % alignVal !== 0) {
            activeSeg.bytes.push(0x90);
            activeSeg.currentOffset += 1;
            emittedBytes.push(0x90);
          }
        }
        recordListing(emittedBytes);
        continue;
      }

      // 4. ORG expr / .ORG expr
      const orgExprStart =
        tokens[0].kind === 'ident' && tokens[0].upper === 'ORG'
          ? 1
          : tokens[0].kind === 'dot' && tokens[1]?.kind === 'ident' && tokens[1].upper === 'ORG'
            ? 2
            : -1;
      if (orgExprStart >= 0) {
        const orgRes = evaluateExpression(tokens.slice(orgExprStart), ctx);
        const newOrg = orgRes.value & 0xffff;
        if (activeSeg.bytes.length === 0 && activeSeg.currentOffset === activeSeg.baseOrg) {
          activeSeg.baseOrg = newOrg;
          activeSeg.currentOffset = newOrg;
          if (firstUserOrg === undefined) firstUserOrg = newOrg;
        } else if (newOrg > activeSeg.currentOffset) {
          const pad = newOrg - activeSeg.currentOffset;
          for (let p = 0; p < pad; p++) activeSeg.bytes.push(0);
          activeSeg.currentOffset = newOrg;
        } else {
          activeSeg.currentOffset = newOrg;
        }
        recordListing([]);
        continue;
      }

      // 5. END [entry_label]
      if (tokens[0].kind === 'ident' && tokens[0].upper === 'END') {
        if (tokens.length > 1 && tokens[1].kind === 'ident') {
          entryLabel = tokens[1].upper;
        }
        stopAssembly = true;
        recordListing([]);
        continue;
      }

      // 6. SEGMENT / ENDS
      if (tokens[0].kind === 'ident' && tokens[0].upper === 'SEGMENT' && tokens[1]?.kind === 'ident') {
        const segName = tokens[1].upper;
        const isStack = segName === 'STACK' || tokens.some((t) => t.upper === 'STACK');
        activeSeg = ensureSegment(segName, isStack);
        currentSegName = segName;
        registerSymbol({
          name: segName,
          kind: 'segment',
          offset: 0,
          segmentName: segName,
          segmentPara: symbolsMap.get(segName)?.segmentPara ?? 0,
          size: 2,
          elements: 1,
          line: pl.lineNum,
        });
        recordListing([]);
        continue;
      }

      if (tokens.length >= 2 && tokens[0].kind === 'ident' && tokens[1].kind === 'ident' && tokens[1].upper === 'SEGMENT') {
        const segName = tokens[0].upper;
        const isStack = segName === 'STACK' || tokens.slice(2).some((t) => t.upper === 'STACK');
        activeSeg = ensureSegment(segName, isStack);
        currentSegName = segName;
        registerSymbol({
          name: segName,
          kind: 'segment',
          offset: 0,
          segmentName: segName,
          segmentPara: symbolsMap.get(segName)?.segmentPara ?? 0,
          size: 2,
          elements: 1,
          line: pl.lineNum,
        });
        recordListing([]);
        continue;
      }

      if (
        (tokens[0].kind === 'ident' && tokens[0].upper === 'ENDS') ||
        (tokens.length >= 2 && tokens[1].kind === 'ident' && tokens[1].upper === 'ENDS')
      ) {
        recordListing([]);
        continue;
      }

      // 7. PROC / ENDP
      if (tokens.length >= 2 && tokens[0].kind === 'ident' && tokens[1].kind === 'ident' && tokens[1].upper === 'PROC') {
        const procName = tokens[0].upper;
        activeProcName = procName;
        registerSymbol({
          name: procName,
          kind: 'proc',
          offset: activeSeg.currentOffset,
          segmentName: activeSeg.name,
          segmentPara: symbolsMap.get(activeSeg.name)?.segmentPara ?? activeSeg.paraOffset,
          size: 2,
          elements: 1,
          line: pl.lineNum,
        });
        recordListing([]);
        continue;
      }

      if (
        (tokens[0].kind === 'ident' && tokens[0].upper === 'ENDP') ||
        (tokens.length >= 2 && tokens[1].kind === 'ident' && tokens[1].upper === 'ENDP')
      ) {
        activeProcName = null;
        recordListing([]);
        continue;
      }

      // 8. EQU / = constant definitions (`NAME EQU expr` or `NAME = expr`)
      if (
        tokens.length >= 3 &&
        tokens[0].kind === 'ident' &&
        ((tokens[1].kind === 'ident' && tokens[1].upper === 'EQU') || tokens[1].kind === 'eq')
      ) {
        const symName = tokens[0].upper;
        const rhs = tokens.slice(2);
        const isTextEqu =
          tokens[1].kind === 'ident' &&
          tokens[1].upper === 'EQU' &&
          rhs.some((t) => t.kind === 'comma' || (t.kind === 'string' && t.text.length > 4));
        if (isTextEqu) {
          textEqus.set(symName, rhs);
          recordListing([]);
          continue;
        }
        const valRes = evaluateExpression(rhs, ctx);
        if (!valRes.resolved) {
          if (tokens[1].kind === 'ident' && tokens[1].upper === 'EQU') {
            textEqus.set(symName, rhs);
            recordListing([]);
            continue;
          }
          if (!isPass1) {
            passErrors.push({ line: pl.lineNum, message: `Unresolved EQU expression for '${symName}'`, severity: 'error' });
          }
        }
        registerSymbol({
          name: symName,
          kind: 'equ',
          offset: valRes.value & 0xffff,
          value: valRes.value,
          segmentName: activeSeg.name,
          segmentPara: activeSeg.paraOffset,
          size: 2,
          elements: 1,
          line: pl.lineNum,
        });
        recordListing([]);
        continue;
      }

      // 9. Label prefix (`label:` ...), unless it's a segment override (`cs: mov ...`)
      let lastColonLabel: string | undefined;
      while (
        cursor + 1 < tokens.length &&
        tokens[cursor].kind === 'ident' &&
        tokens[cursor + 1].kind === 'colon' &&
        !isRegisterName(tokens[cursor].upper)
      ) {
        const lblName = tokens[cursor].upper;
        lastColonLabel = lblName;
        // `label: DB ...` is a variable: let the data directive register it with its real size.
        const nextIsDataDir =
          tokens[cursor + 2]?.kind === 'ident' && tokens[cursor + 2].upper in DATA_DIRECTIVE_SIZE;
        if (!nextIsDataDir) {
          registerSymbol({
            name: lblName,
            kind: 'label',
            offset: activeSeg.currentOffset,
            segmentName: activeSeg.name,
            segmentPara: symbolsMap.get(activeSeg.name)?.segmentPara ?? activeSeg.paraOffset,
            size: 1,
            elements: 1,
            line: pl.lineNum,
          });
        }
        cursor += 2;
      }

      // `label LABEL BYTE|WORD|NEAR|FAR`
      if (
        cursor + 2 < tokens.length &&
        tokens[cursor].kind === 'ident' &&
        tokens[cursor + 1].kind === 'ident' &&
        tokens[cursor + 1].upper === 'LABEL'
      ) {
        const lblName = tokens[cursor].upper;
        const typeTok = tokens[cursor + 2].upper;
        const sz: 1 | 2 | 4 | 8 | 10 =
          typeTok === 'BYTE' ? 1 : typeTok === 'DWORD' ? 4 : typeTok === 'QWORD' ? 8 : typeTok === 'TBYTE' ? 10 : 2;
        registerSymbol({
          name: lblName,
          kind: typeTok === 'NEAR' || typeTok === 'FAR' ? 'label' : 'var',
          offset: activeSeg.currentOffset,
          segmentName: activeSeg.name,
          segmentPara: symbolsMap.get(activeSeg.name)?.segmentPara ?? activeSeg.paraOffset,
          size: sz,
          elements: 1,
          line: pl.lineNum,
        });
        recordListing([]);
        continue;
      }

      if (cursor >= tokens.length) {
        recordListing([]);
        continue;
      }

      // 10. Data definition (`[varName] DB|DW|DD ...`)
      let dataVarName: string | undefined;
      let dataDirTok = tokens[cursor];
      if (
        dataDirTok.kind === 'ident' &&
        !(dataDirTok.upper in DATA_DIRECTIVE_SIZE) &&
        cursor + 1 < tokens.length &&
        tokens[cursor + 1].kind === 'ident' &&
        tokens[cursor + 1].upper in DATA_DIRECTIVE_SIZE
      ) {
        dataVarName = dataDirTok.upper;
        cursor++;
        dataDirTok = tokens[cursor];
      } else if (dataDirTok.kind === 'ident' && dataDirTok.upper in DATA_DIRECTIVE_SIZE) {
        // `label: DB ...` - the colon label (left unregistered above) names this variable.
        dataVarName = lastColonLabel;
      }

      if (dataDirTok.kind === 'ident' && dataDirTok.upper in DATA_DIRECTIVE_SIZE) {
        const elemSize = DATA_DIRECTIVE_SIZE[dataDirTok.upper];
        const varOffset = activeSeg.currentOffset;
        const dataTokens = tokens.slice(cursor + 1);
        const expanded = expandDupTokens(dataTokens, elemSize, ctx, isPass1);
        if (expanded.error && !isPass1) {
          passErrors.push({ line: pl.lineNum, message: expanded.error, severity: 'error' });
        }

        if (dataVarName) {
          registerSymbol({
            name: dataVarName,
            kind: 'var',
            offset: varOffset,
            segmentName: activeSeg.name,
            segmentPara: symbolsMap.get(activeSeg.name)?.segmentPara ?? activeSeg.paraOffset,
            size: elemSize,
            elements: expanded.count,
            line: pl.lineNum,
          });
        }

        activeSeg.bytes.push(...expanded.bytes);
        activeSeg.currentOffset += expanded.bytes.length;
        emittedBytes.push(...expanded.bytes);
        if (prevLineSizes[li] !== -1 && prevLineSizes[li] !== emittedBytes.length) sizeChanged = true;
        prevLineSizes[li] = emittedBytes.length;
        recordListing(emittedBytes);
        continue;
      }

      // 11. Instruction prefixes: `cs:` / `es:` / `ss:` / `ds:` / `REP` / `LOCK`
      const prefixBytes: number[] = [];
      while (cursor < tokens.length) {
        const curTok = tokens[cursor];
        if (
          curTok.kind === 'ident' &&
          (curTok.upper === 'ES' || curTok.upper === 'CS' || curTok.upper === 'SS' || curTok.upper === 'DS') &&
          cursor + 1 < tokens.length &&
          tokens[cursor + 1].kind === 'colon'
        ) {
          prefixBytes.push(PREFIX_BYTE_MAP[curTok.upper]);
          cursor += 2;
          continue;
        }
        if (
          curTok.kind === 'ident' &&
          (curTok.upper === 'REP' ||
            curTok.upper === 'REPE' ||
            curTok.upper === 'REPZ' ||
            curTok.upper === 'REPNE' ||
            curTok.upper === 'REPNZ' ||
            curTok.upper === 'LOCK') &&
          cursor + 1 < tokens.length
        ) {
          prefixBytes.push(PREFIX_BYTE_MAP[curTok.upper]);
          cursor++;
          continue;
        }
        break;
      }

      if (cursor >= tokens.length) {
        activeSeg.bytes.push(...prefixBytes);
        activeSeg.currentOffset += prefixBytes.length;
        emittedBytes.push(...prefixBytes);
        recordListing(emittedBytes);
        continue;
      }

      // 12. Regular Instruction
      const mnemTok = tokens[cursor];
      if (mnemTok.kind !== 'ident') {
        if (!isPass1) {
          passErrors.push({ line: pl.lineNum, message: `Unexpected token '${mnemTok.text}'`, severity: 'error' });
        }
        recordListing([]);
        continue;
      }

      const operandTokens = tokens.slice(cursor + 1);
      const operandGroups = splitTopLevelCommas(operandTokens);

      const enc = encodeInstruction(mnemTok.upper, operandGroups, ctx, {
        currentOffset: activeSeg.currentOffset + prefixBytes.length,
        isPass1,
        forceWideJump: lineStates[li].wideJump,
        isCom: format === 'com',
      });

      if (enc.error && !isPass1) {
        passErrors.push({ line: pl.lineNum, message: enc.error, severity: 'error' });
      }

      // Track if Jcc, LOOPcc, JCXZ, or JMP widened in pass 2+ so subsequent pass keeps monotonic size
      if (
        !isPass1 &&
        ((mnemTok.upper === 'JMP' && enc.bytes.length === 3) ||
          (enc.bytes.length === 5 && enc.bytes[1] === 0x03 && enc.bytes[2] === 0xe9) ||
          (mnemTok.upper === 'LOOP' && enc.bytes.length === 6) ||
          (mnemTok.upper === 'JCXZ' && enc.bytes.length === 7))
      ) {
        lineStates[li].wideJump = true;
      }

      const fullBytes = [...prefixBytes, ...enc.bytes];
      for (const relOff of enc.relocByteOffsets) {
        relocations.push({
          segName: activeSeg.name,
          offset: activeSeg.currentOffset + prefixBytes.length + relOff,
        });
      }

      activeSeg.bytes.push(...fullBytes);
      activeSeg.currentOffset += fullBytes.length;
      emittedBytes.push(...fullBytes);

      if (prevLineSizes[li] !== -1 && prevLineSizes[li] !== emittedBytes.length) {
        sizeChanged = true;
      }
      prevLineSizes[li] = emittedBytes.length;

      recordListing(emittedBytes);
      void activeProcName;
      void currentSegName;
    }

    // Update segment paragraph offsets for next pass
    const segList: SegmentState[] = segmentOrder.map((k) => segmentsMap.get(k)!);
    if (format === 'exe') {
      let curPara = 0;
      for (const seg of segList) {
        seg.paraOffset = curPara;
        const sym = symbolsMap.get(seg.name);
        if (sym && sym.kind === 'segment') {
          if (sym.segmentPara !== curPara) sizeChanged = true;
          sym.segmentPara = curPara;
        }
        const byteLen = seg.bytes.length;
        const paras = Math.ceil(byteLen / 16);
        curPara += paras;
      }
    } else {
      const baseSeg =
        prep.directives.loadSegment ??
        (format === 'boot' ? 0x0000 : 0x0100);
      for (const seg of segList) {
        seg.paraOffset = baseSeg;
      }
    }

    // Resolve entry point
    let entrySegName = segList[0]?.name ?? '(NOSEG)';
    let entryOffset = segList[0]?.baseOrg ?? 0;
    if (entryLabel && symbolsMap.has(entryLabel)) {
      const esym = symbolsMap.get(entryLabel)!;
      entrySegName = esym.segmentName;
      entryOffset = esym.offset;
    } else if (format === 'exe') {
      // Default to first non-stack code segment or CODE segment
      const codeSeg =
        segmentsMap.get('CODE') ??
        segList.find((s) => !s.isStack && s.bytes.length > 0) ??
        segList[0];
      if (codeSeg) {
        entrySegName = codeSeg.name;
        entryOffset = codeSeg.baseOrg;
      }
    }

    return {
      segments: segList,
      segmentOrder,
      relocations,
      listing,
      entrySegName,
      entryOffset,
      firstUserOrg,
      codeStartPhys: 0,
      sizeChanged,
      passErrors,
    };
  }

  // Run pass 1, then converge pass 2..N (up to 6 passes max)
  runPass(true);
  let finalPass = runPass(false);
  for (let iter = 0; iter < 5 && finalPass.sizeChanged; iter++) {
    finalPass = runPass(false);
  }
  errors.push(...finalPass.passErrors);

  // Build final codeImage, binary, initialRegisters, relocations, binf
  let codeImage: Uint8Array;
  let binary: Uint8Array;
  let loadSegment: number;
  let loadOffset: number;
  let initialRegisters: RegisterState;
  const exeRelocs: ExeRelocation[] = [];
  let binf: BinfConfig | undefined;

  if (format === 'exe') {
    // Concatenate paragraph-aligned segments
    let totalBytes = 0;
    for (let s = 0; s < finalPass.segments.length; s++) {
      const seg = finalPass.segments[s];
      const paraAlignedLen =
        s + 1 < finalPass.segments.length ? Math.ceil(seg.bytes.length / 16) * 16 : seg.bytes.length;
      totalBytes += paraAlignedLen;
    }
    codeImage = new Uint8Array(totalBytes);
    let cursor = 0;
    const segParaMap = new Map<string, number>();
    for (let s = 0; s < finalPass.segments.length; s++) {
      const seg = finalPass.segments[s];
      segParaMap.set(seg.name, seg.paraOffset);
      codeImage.set(seg.bytes, cursor);
      const paraAlignedLen =
        s + 1 < finalPass.segments.length ? Math.ceil(seg.bytes.length / 16) * 16 : seg.bytes.length;
      cursor += paraAlignedLen;
    }

    // Build relocations
    for (const rel of finalPass.relocations) {
      exeRelocs.push({
        offset: rel.offset & 0xffff,
        segment: (segParaMap.get(rel.segName) ?? 0) & 0xffff,
      });
    }

    // Build 512-byte MZ header
    const headerSize = 0x200;
    const totalFileSize = headerSize + codeImage.length;
    const e_cblp = totalFileSize % 512;
    const e_cp = Math.ceil(totalFileSize / 512);
    const stackSeg = finalPass.segments.find((s) => s.isStack);
    const e_ss = stackSeg ? stackSeg.paraOffset : 0;
    // emu8086.exe v4.08: a stack segment gives SP = its byte length (0x0100 when empty);
    // no stack segment writes SP = 0.
    const e_sp = stackSeg ? (stackSeg.bytes.length === 0 ? 0x0100 : stackSeg.bytes.length & 0xffff) : 0;
    const e_cs = segParaMap.get(finalPass.entrySegName) ?? 0;
    const e_ip = finalPass.entryOffset & 0xffff;

    binary = new Uint8Array(totalFileSize);
    const writeU16 = (pos: number, v: number) => {
      binary[pos] = v & 0xff;
      binary[pos + 1] = (v >> 8) & 0xff;
    };

    binary[0] = 0x4d; // 'M'
    binary[1] = 0x5a; // 'Z'
    writeU16(0x02, e_cblp);
    writeU16(0x04, e_cp);
    writeU16(0x06, exeRelocs.length);
    writeU16(0x08, 0x0020); // 32 paragraphs = 512 bytes
    writeU16(0x0a, 0x0000); // minalloc
    writeU16(0x0c, 0xffff); // maxalloc
    writeU16(0x0e, e_ss);
    writeU16(0x10, e_sp);
    writeU16(0x12, 0x0000); // checksum
    writeU16(0x14, e_ip);
    writeU16(0x16, e_cs);
    writeU16(0x18, 0x001e); // lfarlc (relocations start at 0x1E in emu8086 v4.08)
    writeU16(0x1a, 0x0000); // overlay
    writeU16(0x1c, 0x0001); // reserved word hardcoded to 0x0001 by emu8086 v4.08

    for (let i = 0; i < exeRelocs.length && 0x1e + i * 4 + 3 < headerSize; i++) {
      writeU16(0x1e + i * 4, exeRelocs[i].offset);
      writeU16(0x1e + i * 4 + 2, exeRelocs[i].segment);
    }

    binary.set(codeImage, headerSize);

    // Compute exact emu8086 MZ checksum: (0xFFFF - sum_u16_le) & 0xFFFF
    let sum16 = 0;
    for (let i = 0; i < binary.length; i += 2) {
      const w = binary[i] | ((binary[i + 1] ?? 0) << 8);
      sum16 = (sum16 + w) & 0xffff;
    }
    writeU16(0x12, (0xffff - sum16) & 0xffff);

    loadSegment = 0x0710;
    loadOffset = 0x0000;
    initialRegisters = {
      ax: 0,
      bx: 0,
      cx: 0,
      dx: 0,
      sp: e_sp & 0xffff,
      bp: 0,
      si: 0,
      di: 0,
      cs: (loadSegment + e_cs) & 0xffff,
      ds: (loadSegment - 0x10) & 0xffff,
      es: (loadSegment - 0x10) & 0xffff,
      ss: (loadSegment + e_ss) & 0xffff,
      ip: e_ip & 0xffff,
      flags: 0x0202,
    };
  } else {
    // COM / BIN / BOOT single-image formats
    const seg = finalPass.segments[0];
    codeImage = new Uint8Array(seg ? seg.bytes : []);
    binary = codeImage;

    if (format === 'com') {
      const org = finalPass.firstUserOrg ?? 0x0100;
      loadSegment = prep.directives.loadSegment ?? 0x0700;
      loadOffset = org & 0xffff;
      initialRegisters = {
        ax: 0,
        bx: 0,
        cx: 0,
        dx: 0,
        sp: 0xfffe,
        bp: 0,
        si: 0,
        di: 0,
        cs: loadSegment,
        ds: loadSegment,
        es: loadSegment,
        ss: loadSegment,
        ip: loadOffset,
        flags: 0x0202,
      };
    } else if (format === 'boot') {
      const org = finalPass.firstUserOrg ?? 0x7c00;
      loadSegment = prep.directives.loadSegment ?? 0x0000;
      loadOffset = prep.directives.loadOffset ?? (org & 0xffff);
      initialRegisters = {
        ax: prep.directives.registers.ax ?? 0,
        bx: prep.directives.registers.bx ?? 0,
        cx: prep.directives.registers.cx ?? 0,
        dx: prep.directives.registers.dx ?? 0,
        sp: prep.directives.registers.sp ?? 0xfffe,
        bp: prep.directives.registers.bp ?? 0,
        si: prep.directives.registers.si ?? 0,
        di: prep.directives.registers.di ?? 0,
        cs: prep.directives.registers.cs ?? loadSegment,
        ds: prep.directives.registers.ds ?? loadSegment,
        es: prep.directives.registers.es ?? loadSegment,
        ss: prep.directives.registers.ss ?? loadSegment,
        ip: prep.directives.registers.ip ?? loadOffset,
        flags: 0x0202,
      };
      binf = {
        loadSegment,
        loadOffset,
        registers: { ...initialRegisters },
        memPatches: prep.directives.memPatches,
      };
    } else {
      // BIN
      const org = finalPass.firstUserOrg ?? 0x0000;
      loadSegment = prep.directives.loadSegment ?? 0x0500;
      loadOffset = prep.directives.loadOffset ?? (org & 0xffff);
      initialRegisters = {
        ax: prep.directives.registers.ax ?? 0,
        bx: prep.directives.registers.bx ?? 0,
        cx: prep.directives.registers.cx ?? 0,
        dx: prep.directives.registers.dx ?? 0,
        sp: prep.directives.registers.sp ?? 0xfffe,
        bp: prep.directives.registers.bp ?? 0,
        si: prep.directives.registers.si ?? 0,
        di: prep.directives.registers.di ?? 0,
        cs: prep.directives.registers.cs ?? loadSegment,
        ds: prep.directives.registers.ds ?? loadSegment,
        es: prep.directives.registers.es ?? loadSegment,
        ss: prep.directives.registers.ss ?? loadSegment,
        ip: prep.directives.registers.ip ?? loadOffset,
        flags: 0x0202,
      };
      binf = {
        loadSegment,
        loadOffset,
        registers: { ...initialRegisters },
        memPatches: prep.directives.memPatches,
      };
    }
  }

  // Recompute exact physical addresses in listing and symbols based on loadSegment
  const lineToAddr = new Map<number, number>();
  const addrToLine = new Map<number, number>();

  for (const entry of finalPass.listing) {
    const runtimeSeg = format === 'exe' ? (loadSegment + entry.segment) & 0xffff : loadSegment;
    entry.segment = runtimeSeg;
    entry.physAddr = physAddr(runtimeSeg, entry.offset);
    if (entry.bytes.length > 0 && entry.line > 0) {
      if (!lineToAddr.has(entry.line)) {
        lineToAddr.set(entry.line, entry.physAddr);
      }
      if (!addrToLine.has(entry.physAddr)) {
        addrToLine.set(entry.physAddr, entry.line);
      }
    }
  }

  const symbols: SymbolEntry[] = [];
  for (const key of symbolOrder) {
    const s = symbolsMap.get(key)!;
    const runtimeSeg = format === 'exe' ? (loadSegment + s.segmentPara) & 0xffff : loadSegment;
    symbols.push({
      name: s.name,
      segment: s.kind === 'segment' ? s.segmentPara : runtimeSeg,
      segmentName: s.segmentName,
      offset: s.offset,
      physAddr: physAddr(runtimeSeg, s.offset),
      size: s.size,
      elements: s.elements,
      kind: s.kind,
      value: s.value,
      line: s.line,
    });
  }

  const hasErrors = errors.some((e) => e.severity === 'error');
  const listingText = formatListingText(
    finalPass.listing,
    prep.directives.programName,
    format,
    binary,
    exeRelocs
  );
  const symbolText = formatSymbolText(symbols, prep.directives.programName, format);

  return {
    ok: !hasErrors,
    format,
    binary,
    codeImage,
    loadSegment,
    loadOffset,
    initialRegisters,
    relocations: exeRelocs,
    binf,
    symbols,
    listing: finalPass.listing,
    lineToAddr,
    addrToLine,
    startDevices: prep.directives.startDevices,
    errors,
    listingText,
    symbolText,
  };
}
