import { OutputFormat, VirtualDeviceId, MemPatch, RegisterState } from '../types';
import { EMU8086_INC_SOURCE } from '../emu8086Inc';
import { stripComments, parseNumberLiteral } from './lexer';

export interface PreprocessedLine {
  lineNum: number;       // 1-based original user line number (0 for macro/include synthetic lines if not mapped)
  source: string;        // raw line text for listing
  clean: string;         // line with comments stripped (single-line; COMMENT block stripped)
  fromInclude: boolean;
  fromMacro: boolean;
}

export interface DirectiveMetadata {
  requestedFormat?: OutputFormat;
  loadSegment?: number;
  loadOffset?: number;
  registers: Partial<RegisterState>;
  memPatches: MemPatch[];
  startDevices: VirtualDeviceId[];
  programName?: string;
}

export interface PreprocessResult {
  lines: PreprocessedLine[];
  directives: DirectiveMetadata;
  errors: Array<{ line: number; message: string; severity: 'error' | 'warning' }>;
}

interface MacroDef {
  name: string;
  params: string[];
  body: string[];
}

const DEVICE_NAME_MAP: Record<string, VirtualDeviceId> = {
  'LED_DISPLAY.EXE': 'led_display',
  'LED_DISPLAY': 'led_display',
  'TRAFFIC_LIGHTS.EXE': 'traffic_lights',
  'TRAFFIC_LIGHTS': 'traffic_lights',
  'STEPPER_MOTOR.EXE': 'stepper_motor',
  'STEPPER_MOTOR': 'stepper_motor',
  'THERMOMETER.EXE': 'thermometer',
  'THERMOMETER': 'thermometer',
  'ROBOT.EXE': 'robot',
  'ROBOT': 'robot',
  'PRINTER.EXE': 'printer',
  'PRINTER': 'printer',
  'SIMPLE.EXE': 'simple',
  'SIMPLE': 'simple',
  'VGA_STATE.EXE': 'vga_state',
  'VGA_STATE': 'vga_state',
};

function parseHashNumber(val: string): number | null {
  const trimmed = val.trim();
  if (!trimmed) return null;
  const parsed = parseNumberLiteral(trimmed, 16);
  if (parsed !== null) return parsed & 0xffff;
  return null;
}

function parseAddrSpec(spec: string): number | null {
  const s = spec.trim();
  const colonIdx = s.indexOf(':');
  if (colonIdx >= 0) {
    const seg = parseInt(s.slice(0, colonIdx), 16);
    const off = parseInt(s.slice(colonIdx + 1), 16);
    if (Number.isNaN(seg) || Number.isNaN(off)) return null;
    return (((seg & 0xffff) << 4) + (off & 0xffff)) & 0xfffff;
  }
  const phys = parseInt(s, 16);
  if (Number.isNaN(phys)) return null;
  return phys & 0xfffff;
}

function parseMemDirective(raw: string): MemPatch[] {
  const patches: MemPatch[] = [];
  const entries = raw.split('-');
  for (const entry of entries) {
    const commaIdx = entry.indexOf(',');
    if (commaIdx < 0) continue;
    const addrStr = entry.slice(0, commaIdx).trim();
    const hexStr = entry.slice(commaIdx + 1).replace(/\s+/g, '');
    const phys = parseAddrSpec(addrStr);
    if (phys === null || hexStr.length < 2) continue;
    const bytes: number[] = [];
    for (let i = 0; i + 1 < hexStr.length; i += 2) {
      const b = parseInt(hexStr.slice(i, i + 2), 16);
      if (!Number.isNaN(b)) bytes.push(b & 0xff);
    }
    if (bytes.length > 0) patches.push({ physAddr: phys, bytes });
  }
  return patches;
}

function extractHashDirectives(line: string, meta: DirectiveMetadata): string {
  const regex = /#([^#\r\n]+)#/g;
  return line.replace(regex, (_full, inner: string) => {
    const t = inner.trim();
    const u = t.toUpperCase();
    if (u === 'MAKE_COM') meta.requestedFormat = 'com';
    else if (u === 'MAKE_EXE') meta.requestedFormat = 'exe';
    else if (u === 'MAKE_BIN') meta.requestedFormat = 'bin';
    else if (u === 'MAKE_BOOT') meta.requestedFormat = 'boot';
    else if (u.startsWith('START=')) {
      const devRaw = t.slice(6).trim().toUpperCase().replace(/^.*[/\\]/, '');
      const devId = DEVICE_NAME_MAP[devRaw];
      if (devId && !meta.startDevices.includes(devId)) {
        meta.startDevices.push(devId);
      }
    } else if (u.startsWith('LOAD_SEGMENT=')) {
      const v = parseHashNumber(t.slice(13));
      if (v !== null) meta.loadSegment = v;
    } else if (u.startsWith('LOAD_OFFSET=')) {
      const v = parseHashNumber(t.slice(12));
      if (v !== null) meta.loadOffset = v;
    } else if (u.startsWith('MEM=')) {
      meta.memPatches.push(...parseMemDirective(t.slice(4)));
    } else {
      const eqIdx = u.indexOf('=');
      if (eqIdx > 0) {
        const regName = u.slice(0, eqIdx).trim().toLowerCase();
        const val = parseHashNumber(t.slice(eqIdx + 1));
        if (val !== null) {
          const regKeys: Array<keyof RegisterState> = [
            'ax', 'bx', 'cx', 'dx', 'sp', 'bp', 'si', 'di', 'cs', 'ds', 'es', 'ss', 'ip',
          ];
          if (regKeys.includes(regName as keyof RegisterState)) {
            meta.registers[regName as keyof RegisterState] = val;
          }
        }
      }
    }
    return '';
  });
}

function scanDeviceMentions(rawSource: string, meta: DirectiveMetadata): void {
  const upper = rawSource.toUpperCase();
  for (const [exeName, devId] of Object.entries(DEVICE_NAME_MAP)) {
    if (exeName.endsWith('.EXE') && upper.includes(exeName)) {
      if (!meta.startDevices.includes(devId)) {
        meta.startDevices.push(devId);
      }
    }
  }
}

function splitMacroArgs(argStr: string): string[] {
  const args: string[] = [];
  let cur = '';
  let quote: string | null = null;
  let depth = 0;
  for (let i = 0; i < argStr.length; i++) {
    const ch = argStr[i];
    if (quote) {
      cur += ch;
      if (ch === quote) {
        if (i + 1 < argStr.length && argStr[i + 1] === quote) {
          cur += argStr[++i];
        } else {
          quote = null;
        }
      }
      continue;
    }
    if (ch === "'" || ch === '"') {
      quote = ch;
      cur += ch;
    } else if (ch === '(' || ch === '[') {
      depth++;
      cur += ch;
    } else if ((ch === ')' || ch === ']') && depth > 0) {
      depth--;
      cur += ch;
    } else if (ch === ',' && depth === 0) {
      args.push(cur.trim());
      cur = '';
    } else {
      cur += ch;
    }
  }
  if (cur.trim().length > 0 || args.length > 0) {
    args.push(cur.trim());
  }
  return args;
}

function replaceIdentifiersOutsideStrings(line: string, replacements: Map<string, string>): string {
  if (replacements.size === 0) return line;
  let out = '';
  let i = 0;
  const len = line.length;
  while (i < len) {
    const ch = line[i];
    if (ch === "'" || ch === '"') {
      const q = ch;
      out += ch;
      i++;
      while (i < len) {
        out += line[i];
        if (line[i] === q) {
          if (i + 1 < len && line[i + 1] === q) {
            out += line[i + 1];
            i += 2;
            continue;
          }
          i++;
          break;
        }
        i++;
      }
      continue;
    }
    if (ch === ';') {
      out += line.slice(i);
      break;
    }
    if (/[A-Za-z_@?]/.test(ch)) {
      let j = i + 1;
      while (j < len && /[A-Za-z0-9_@$?]/.test(line[j])) j++;
      const word = line.slice(i, j);
      const rep = replacements.get(word.toUpperCase());
      out += rep !== undefined ? rep : word;
      i = j;
      continue;
    }
    out += ch;
    i++;
  }
  return out;
}

export function preprocess(source: string): PreprocessResult {
  const directives: DirectiveMetadata = {
    registers: {},
    memPatches: [],
    startDevices: [],
  };
  const errors: Array<{ line: number; message: string; severity: 'error' | 'warning' }> = [];

  scanDeviceMentions(source, directives);

  // Step 1: Parse raw lines, handle INCLUDE 'emu8086.inc' and COMMENT blocks
  interface RawLine {
    lineNum: number;
    raw: string;
    sourceText: string;
    fromInclude: boolean;
  }

  const rawLines: RawLine[] = [];
  const userLines = source.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
  let commentDelim: string | null = null;

  for (let idx = 0; idx < userLines.length; idx++) {
    const lineNum = idx + 1;
    const origLine = userLines[idx];
    let raw = origLine;

    if (commentDelim !== null) {
      const closeIdx = raw.indexOf(commentDelim);
      if (closeIdx >= 0) {
        raw = raw.slice(closeIdx + 1);
        commentDelim = null;
      } else {
        rawLines.push({ lineNum, raw: '', sourceText: origLine, fromInclude: false });
        continue;
      }
    }

    const withoutHash = extractHashDirectives(raw, directives);
    const trimmed = stripComments(withoutHash).trim();

    // COMMENT <delim> ... <delim>
    const commentMatch = trimmed.match(/^COMMENT\s+(\S)(.*)$/i);
    if (commentMatch) {
      const delim = commentMatch[1];
      const rest = commentMatch[2];
      const closeIdx = rest.indexOf(delim);
      if (closeIdx < 0) {
        commentDelim = delim;
        raw = '';
      } else {
        raw = rest.slice(closeIdx + 1);
      }
      rawLines.push({ lineNum, raw, sourceText: origLine, fromInclude: false });
      continue;
    }

    // NAME "foo"
    const nameMatch = trimmed.match(/^NAME\s+["']([^"']+)["']$/i);
    if (nameMatch) {
      directives.programName = nameMatch[1];
      rawLines.push({ lineNum, raw: '', sourceText: origLine, fromInclude: false });
      continue;
    }

    // INCLUDE 'emu8086.inc' or INCLUDE "emu8086.inc"
    const incMatch = trimmed.match(/^INCLUDE\s+['"]?([^'"]+)['"]?$/i);
    if (incMatch) {
      const incFile = incMatch[1].trim().toLowerCase().replace(/^.*[/\\]/, '');
      rawLines.push({ lineNum, raw: '', sourceText: origLine, fromInclude: false });
      if (incFile === 'emu8086.inc') {
        const incLines = EMU8086_INC_SOURCE.replace(/\r\n/g, '\n').split('\n');
        for (const incLine of incLines) {
          rawLines.push({ lineNum, raw: incLine, sourceText: incLine, fromInclude: true });
        }
      } else {
        errors.push({
          line: lineNum,
          message: `Unknown include file '${incMatch[1]}' (only emu8086.inc is bundled)`,
          severity: 'warning',
        });
      }
      continue;
    }

    rawLines.push({ lineNum, raw, sourceText: origLine, fromInclude: false });
  }

  // Step 2: Collect MACRO definitions and expand macro invocations recursively
  const macros = new Map<string, MacroDef>();
  let macroCounter = 0;

  function expandLines(
    inputLines: Array<{ lineNum: number; raw: string; sourceText: string; fromInclude: boolean; fromMacro: boolean }>,
    depth: number
  ): PreprocessedLine[] {
    if (depth > 32) {
      errors.push({ line: 1, message: 'Macro expansion depth exceeded (possible recursion)', severity: 'error' });
      return [];
    }

    const out: PreprocessedLine[] = [];
    let i = 0;
    let localCommentDelim: string | null = null;

    while (i < inputLines.length) {
      const item = inputLines[i];
      let lineText = item.raw;

      if (localCommentDelim !== null) {
        const closeIdx = lineText.indexOf(localCommentDelim);
        if (closeIdx >= 0) {
          lineText = lineText.slice(closeIdx + 1);
          localCommentDelim = null;
        } else {
          out.push({
            lineNum: item.lineNum,
            source: item.sourceText,
            clean: '',
            fromInclude: item.fromInclude,
            fromMacro: item.fromMacro,
          });
          i++;
          continue;
        }
      }

      const withoutHash = extractHashDirectives(lineText, directives);
      const clean = stripComments(withoutHash).trim();

      const cMatch = clean.match(/^COMMENT\s+(\S)(.*)$/i);
      if (cMatch) {
        if (!cMatch[2].includes(cMatch[1])) localCommentDelim = cMatch[1];
        out.push({
          lineNum: item.lineNum,
          source: item.sourceText,
          clean: '',
          fromInclude: item.fromInclude,
          fromMacro: item.fromMacro,
        });
        i++;
        continue;
      }

      // Check MACRO definition: `NAME MACRO [p1, p2, ...]` or `MACRO NAME ...`
      const macroDefMatch = clean.match(/^([A-Za-z_@?][A-Za-z0-9_@$?]*)\s+MACRO(?:\s+(.*))?$/i);
      if (macroDefMatch) {
        const mName = macroDefMatch[1].toUpperCase();
        const paramsRaw = macroDefMatch[2] ?? '';
        const params = paramsRaw
          ? paramsRaw.split(',').map((p) => p.trim().toUpperCase()).filter(Boolean)
          : [];
        const body: string[] = [];
        let nesting = 1;
        i++;
        while (i < inputLines.length && nesting > 0) {
          const bClean = stripComments(inputLines[i].raw).trim();
          if (/^[A-Za-z_@?][A-Za-z0-9_@$?]*\s+MACRO\b/i.test(bClean)) {
            nesting++;
          } else if (/^(?:[A-Za-z_@?$][A-Za-z0-9_@$?]*\s+)?ENDM\b/i.test(bClean)) {
            nesting--;
            if (nesting === 0) {
              i++;
              break;
            }
          }
          body.push(inputLines[i].raw);
          i++;
        }
        macros.set(mName, { name: mName, params, body });
        if (!item.fromInclude && !item.fromMacro) {
          out.push({
            lineNum: item.lineNum,
            source: item.sourceText,
            clean: '',
            fromInclude: false,
            fromMacro: false,
          });
        }
        continue;
      }

      // Check macro invocation (may have a leading label `lbl: MACRO_NAME args`)
      let labelPrefix = '';
      let stmt = clean;
      const lblMatch = clean.match(/^([A-Za-z_@?][A-Za-z0-9_@$?]*\s*:)\s*(.*)$/);
      if (lblMatch) {
        labelPrefix = lblMatch[1];
        stmt = lblMatch[2].trim();
      }

      if (stmt) {
        const invMatch = stmt.match(/^([A-Za-z_@?][A-Za-z0-9_@$?]*)(?:\s+(.*))?$/);
        if (invMatch) {
          const candName = invMatch[1].toUpperCase();
          const macro = macros.get(candName);
          if (macro) {
            if (labelPrefix) {
              out.push({
                lineNum: item.lineNum,
                source: item.sourceText,
                clean: labelPrefix,
                fromInclude: item.fromInclude,
                fromMacro: item.fromMacro,
              });
            } else if (!item.fromInclude && !item.fromMacro) {
              // Keep comment-only marker for user source line in listing
              out.push({
                lineNum: item.lineNum,
                source: item.sourceText,
                clean: '',
                fromInclude: false,
                fromMacro: false,
              });
            }

            const invokeId = ++macroCounter;
            const argsStr = invMatch[2] ?? '';
            const actualArgs = argsStr ? splitMacroArgs(argsStr) : [];
            const replacements = new Map<string, string>();
            for (let p = 0; p < macro.params.length; p++) {
              replacements.set(macro.params[p], actualArgs[p] ?? '');
            }

            const expandedBody: Array<{
              lineNum: number;
              raw: string;
              sourceText: string;
              fromInclude: boolean;
              fromMacro: boolean;
            }> = [];
            for (const bLine of macro.body) {
              const bClean = stripComments(bLine).trim();
              const localMatch = bClean.match(/^LOCAL\s+(.*)$/i);
              if (localMatch) {
                const locals = localMatch[1].split(',').map((s) => s.trim()).filter(Boolean);
                for (const loc of locals) {
                  replacements.set(loc.toUpperCase(), `??_${macro.name}_${invokeId}_${loc}`);
                }
                continue;
              }
              const substituted = replaceIdentifiersOutsideStrings(bLine, replacements);
              expandedBody.push({
                lineNum: item.lineNum,
                raw: substituted,
                sourceText: substituted,
                fromInclude: item.fromInclude,
                fromMacro: true,
              });
            }

            const rec = expandLines(expandedBody, depth + 1);
            out.push(...rec);
            i++;
            continue;
          }
        }
      }

      out.push({
        lineNum: item.lineNum,
        source: item.sourceText,
        clean,
        fromInclude: item.fromInclude,
        fromMacro: item.fromMacro,
      });
      i++;
    }

    return out;
  }

  const lines = expandLines(
    rawLines.map((r) => ({ ...r, fromMacro: false })),
    0
  );

  return { lines, directives, errors };
}
