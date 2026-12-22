import React, { useEffect, useMemo, useRef, useState } from 'react';
import { AlertCircle, AlertTriangle } from 'lucide-react';
import type { AssemblerError, SymbolEntry } from '../core/types';

export interface CodeEditorProps {
  code: string;
  onChange: (next: string) => void;
  errors?: AssemblerError[];
  symbols?: SymbolEntry[];
  activeLine?: number | null;
  jumpToLine?: { line: number; nonce: number } | null;
  bookmarks?: Set<number>;
  onToggleBookmark?: (line: number) => void;
  showLineNumbers?: boolean;
  fontSize?: number;
  onCompile?: () => void;
  onEmulate?: () => void;
  onSave?: () => void;
  onStatus?: (msg: string) => void;
  readOnly?: boolean;
  theme?: 'studio' | 'classic';
}

const INT_INFO: Record<string, string> = {
  '20': 'DOS: terminate program',
  '21': 'DOS function (service in AH)',
  '10': 'BIOS video service (AH)',
  '11': 'BIOS equipment list',
  '12': 'BIOS memory size',
  '13': 'BIOS disk service (AH)',
  '14': 'BIOS serial port',
  '15': 'BIOS system service',
  '16': 'BIOS keyboard service (AH)',
  '17': 'BIOS printer service',
  '19': 'BIOS bootstrap loader',
  '1a': 'BIOS time of day',
  '05': 'print screen',
  '03': 'breakpoint (debug)',
};

/** A short right-margin hint for a source line: interrupt name or a number in dec/hex/bin. */
function lineHint(line: string): string | null {
  const code = line.replace(/;.*$/, '');
  const intM = code.match(/\bint\s+([0-9a-fA-F]{1,2})h?\b/i);
  if (intM) {
    const key = parseInt(intM[1], 16).toString(16).padStart(2, '0');
    const desc = INT_INFO[key] ?? INT_INFO[intM[1].toLowerCase()];
    if (desc) return `int ${intM[1].toUpperCase()}h → ${desc}`;
  }
  // First numeric literal → conversions.
  let val: number | null = null;
  let hexM: RegExpMatchArray | null;
  if ((hexM = code.match(/\b0x([0-9a-fA-F]+)\b/))) val = parseInt(hexM[1], 16);
  else if ((hexM = code.match(/\b([0-9][0-9a-fA-F]*)h\b/))) val = parseInt(hexM[1], 16);
  else if ((hexM = code.match(/\b([01]+)b\b/))) val = parseInt(hexM[1], 2);
  else if ((hexM = code.match(/(?:^|[\s,])(\d{2,})(?![0-9a-fA-Fhb])/))) val = parseInt(hexM[1], 10);
  if (val !== null && val >= 0 && val <= 0xffff) {
    const ch = val >= 32 && val < 127 ? ` '${String.fromCharCode(val)}'` : '';
    return `${val} = ${val.toString(16).toUpperCase()}h = ${val.toString(2)}b${ch}`;
  }
  return null;
}

/** Tab-expandable snippets; `|` marks where the caret lands after expansion. */
const SNIPPETS: Record<string, string> = {
  '.com':
    'org 100h\n\n    mov ah, 09h\n    mov dx, offset msg\n    int 21h\n\n    mov ax, 4c00h\n    int 21h\n\nmsg db "|$"',
  '.exe':
    '.model small\n.stack 100h\n.data\n    msg db "|$"\n.code\nmain proc\n    mov ax, @data\n    mov ds, ax\n    mov ah, 09h\n    lea dx, msg\n    int 21h\n    mov ax, 4c00h\n    int 21h\nmain endp\nend main',
  proc: '|proc_name proc\n    \n    ret\nproc_name endp',
  loop: 'mov cx, |10\nnext:\n    \n    loop next',
  print: 'mov ah, 09h\n    mov dx, offset |msg\n    int 21h',
  exit: 'mov ax, 4c00h\n    int 21h|',
};

/** The identifier that the caret at `pos` sits inside or just after. */
function identAround(text: string, pos: number): { word: string; start: number; end: number } {
  const isIdent = (c: string) => /[A-Za-z0-9_@?$.]/.test(c);
  let start = pos;
  while (start > 0 && isIdent(text[start - 1])) start--;
  let end = pos;
  while (end < text.length && isIdent(text[end])) end++;
  return { word: text.slice(start, end), start, end };
}

/** Reindents assembly like the desktop app: labels/directives at column 0, instructions one tab in. */
function formatAsm(src: string): string {
  const DIR0 = /^(?:[#.]|org\b|name\b|title\b|include\b|.*\bsegment\b|.*\bends\b|end\b|assume\b|.*\bproc\b|.*\bendp\b|.*\bmacro\b|.*\bendm\b|model\b|\.?stack\b|\.?data\b|\.?code\b)/i;
  return src
    .split('\n')
    .map((raw) => {
      const line = raw.replace(/\s+$/, '');
      const t = line.trim();
      if (t === '') return '';
      const codePart = t.replace(/;.*$/, '').trim();
      // Labels (foo:), data/EQU definitions (msg db ...) and directives stay at column 0;
      // instructions are indented one tab.
      const isDataDef = /^[A-Za-z_@?$][\w@?$]*\s+(db|dw|dd|dq|dt|equ)\b/i.test(codePart);
      if (codePart === '' || /^[A-Za-z_@?$][\w@?$]*:/.test(codePart) || isDataDef || DIR0.test(codePart)) return t;
      return '    ' + t;
    })
    .join('\n')
    .replace(/\n{3,}/g, '\n\n');
}

const INSTRUCTIONS = new Set([
  'mov', 'xchg', 'lea', 'lds', 'les', 'lahf', 'sahf', 'push', 'pop', 'pusha', 'popa',
  'pushf', 'popf', 'in', 'out', 'xlat', 'xlatb',
  'add', 'adc', 'inc', 'sub', 'sbb', 'dec', 'neg', 'cmp', 'mul', 'imul', 'div', 'idiv',
  'cbw', 'cwd', 'aaa', 'aas', 'aam', 'aad', 'daa', 'das',
  'and', 'or', 'xor', 'not', 'test', 'shl', 'sal', 'shr', 'sar', 'rol', 'ror', 'rcl', 'rcr',
  'jmp', 'je', 'jz', 'jne', 'jnz', 'jb', 'jnae', 'jc', 'jnb', 'jae', 'jnc',
  'jbe', 'jna', 'ja', 'jnbe', 'jl', 'jnge', 'jge', 'jnl', 'jle', 'jng', 'jg', 'jnle',
  'js', 'jns', 'jo', 'jno', 'jp', 'jpe', 'jnp', 'jpo', 'jcxz',
  'loop', 'loope', 'loopz', 'loopne', 'loopnz',
  'call', 'ret', 'retf', 'iret', 'int', 'into',
  'movsb', 'movsw', 'cmpsb', 'cmpsw', 'scasb', 'scasw', 'lodsb', 'lodsw', 'stosb', 'stosw',
  'rep', 'repe', 'repz', 'repne', 'repnz',
  'clc', 'stc', 'cmc', 'cld', 'std', 'cli', 'sti', 'hlt', 'nop', 'wait', 'lock',
  // emu8086.inc macros
  'print', 'printn', 'putc', 'gotoxy', 'clear_screen', 'cursoron', 'cursoroff',
]);

const REGISTERS = new Set([
  'ax', 'bx', 'cx', 'dx', 'al', 'ah', 'bl', 'bh', 'cl', 'ch', 'dl', 'dh',
  'sp', 'bp', 'si', 'di', 'cs', 'ds', 'es', 'ss', 'ip', 'flags',
]);

const DIRECTIVES = new Set([
  'org', 'db', 'dw', 'dd', 'dup', 'equ', 'segment', 'ends', 'end', 'proc', 'endp',
  'macro', 'endm', 'local', 'include', 'offset', 'seg', 'byte', 'word', 'dword',
  'ptr', 'short', 'near', 'far', 'assume', 'model', 'small', 'tiny', 'stack', 'data', 'code',
  'define_scan_num', 'define_print_num', 'define_print_num_uns', 'define_print_string',
  'define_get_string', 'define_pthis', 'define_clear_screen', 'name', 'title',
]);

interface TokenSpan {
  text: string;
  kind: 'plain' | 'comment' | 'directive_hash' | 'string' | 'instruction' | 'register' | 'directive' | 'number' | 'label';
}

function tokenizeLine(line: string): TokenSpan[] {
  const tokens: TokenSpan[] = [];
  let i = 0;
  const n = line.length;

  while (i < n) {
    const ch = line[i];

    // Comment
    if (ch === ';') {
      tokens.push({ text: line.slice(i), kind: 'comment' });
      break;
    }

    // #directive#
    if (ch === '#') {
      const end = line.indexOf('#', i + 1);
      if (end !== -1) {
        tokens.push({ text: line.slice(i, end + 1), kind: 'directive_hash' });
        i = end + 1;
        continue;
      }
    }

    // String literal
    if (ch === '"' || ch === "'") {
      const quote = ch;
      let j = i + 1;
      while (j < n && line[j] !== quote) {
        j++;
      }
      if (j < n) j++;
      tokens.push({ text: line.slice(i, j), kind: 'string' });
      i = j;
      continue;
    }

    // Whitespace
    if (/\s/.test(ch)) {
      let j = i + 1;
      while (j < n && /\s/.test(line[j])) j++;
      tokens.push({ text: line.slice(i, j), kind: 'plain' });
      i = j;
      continue;
    }

    // Identifier or number
    if (/[A-Za-z0-9_@$.?]/.test(ch)) {
      let j = i + 1;
      while (j < n && /[A-Za-z0-9_@$.?]/.test(line[j])) j++;
      const word = line.slice(i, j);
      const lower = word.toLowerCase();

      if (j < n && line[j] === ':') {
        tokens.push({ text: word + ':', kind: 'label' });
        i = j + 1;
        continue;
      }

      if (/^(0x[0-9a-f]+|0b[01]+|[0-9][0-9a-f]*h|[01]+b|[0-7]+[oq]|[0-9]+)$/i.test(word)) {
        tokens.push({ text: word, kind: 'number' });
      } else if (INSTRUCTIONS.has(lower)) {
        tokens.push({ text: word, kind: 'instruction' });
      } else if (REGISTERS.has(lower)) {
        tokens.push({ text: word, kind: 'register' });
      } else if (DIRECTIVES.has(lower)) {
        tokens.push({ text: word, kind: 'directive' });
      } else {
        tokens.push({ text: word, kind: 'plain' });
      }
      i = j;
      continue;
    }

    tokens.push({ text: ch, kind: 'plain' });
    i++;
  }

  return tokens;
}

function tokenClass(kind: TokenSpan['kind'], isClassic: boolean): string {
  if (isClassic) {
    // Authentic emu8086 v4.08 CodeMax syntax highlighting
    switch (kind) {
      case 'comment':
        return 'text-[#008000] italic';
      case 'directive_hash':
        return 'text-[#800080] font-bold';
      case 'string':
        return 'text-[#008080]';
      case 'instruction':
        return 'text-[#0000ff] font-bold';
      case 'register':
        return 'text-[#800000] font-bold';
      case 'directive':
        return 'text-[#800080] font-bold';
      case 'number':
        return 'text-[#000000]';
      case 'label':
        return 'text-[#000080] font-bold';
      default:
        return 'text-[#000000]';
    }
  }

  switch (kind) {
    case 'comment':
      return 'text-slate-500 italic';
    case 'directive_hash':
      return 'text-fuchsia-400 font-semibold';
    case 'string':
      return 'text-emerald-400';
    case 'instruction':
      return 'text-sky-400 font-semibold';
    case 'register':
      return 'text-amber-300 font-semibold';
    case 'directive':
      return 'text-indigo-400 font-semibold';
    case 'number':
      return 'text-orange-300';
    case 'label':
      return 'text-yellow-300 font-semibold';
    default:
      return 'text-slate-100';
  }
}

export const CodeEditor: React.FC<CodeEditorProps> = ({
  code,
  onChange,
  errors = [],
  symbols = [],
  activeLine = null,
  jumpToLine = null,
  bookmarks,
  onToggleBookmark,
  showLineNumbers = true,
  fontSize = 13,
  onCompile,
  onEmulate,
  onSave,
  onStatus,
  readOnly = false,
  theme = 'classic',
}) => {
  const isClassic = theme === 'classic';
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const preRef = useRef<HTMLPreElement>(null);
  const gutterRef = useRef<HTMLDivElement>(null);

  const [cursorInfo, setCursorInfo] = useState({ line: 1, col: 1 });
  const lineHeight = Math.round(fontSize * 1.54);
  const charWidth = fontSize * 0.6; // monospace advance width, for caret-anchored popups

  const lines = useMemo(() => code.split('\n'), [code]);

  // Completion candidates: mnemonics, registers, directives, and the user's own symbols.
  const symbolNames = useMemo(
    () => symbols.filter((s) => s.kind !== 'segment').map((s) => s.name),
    [symbols]
  );
  const candidates = useMemo(() => {
    const set = new Set<string>();
    for (const s of INSTRUCTIONS) set.add(s);
    for (const s of REGISTERS) set.add(s);
    for (const s of DIRECTIVES) set.add(s);
    for (const n of symbolNames) set.add(n.toLowerCase());
    return [...set];
  }, [symbolNames]);
  const symbolByName = useMemo(() => {
    const m = new Map<string, SymbolEntry>();
    for (const s of symbols) m.set(s.name.toUpperCase(), s);
    return m;
  }, [symbols]);

  // Autocomplete popup state + tracked scroll offset for caret-anchored positioning.
  const [ac, setAc] = useState<{ items: string[]; index: number; start: number } | null>(null);
  const [scroll, setScroll] = useState({ top: 0, left: 0 });

  const jumpToEditorLine = (line: number) => {
    const ta = textareaRef.current;
    if (!ta) return;
    const target = Math.max(1, Math.min(lines.length, line));
    let charIdx = 0;
    for (let i = 0; i < target - 1; i++) charIdx += lines[i].length + 1;
    ta.focus();
    ta.setSelectionRange(charIdx, charIdx);
    ta.scrollTop = Math.max(0, (target - 4) * lineHeight);
    syncScroll();
    updateCursorPos();
  };

  const refreshAutocomplete = (ta: HTMLTextAreaElement) => {
    if (readOnly) return;
    const pos = ta.selectionStart ?? 0;
    const { word, start, end } = identAround(ta.value, pos);
    // Only while typing the tail of a word (caret at its end), 1+ chars, not a pure number.
    if (end !== pos || word.length < 1 || /^[0-9]/.test(word)) {
      setAc(null);
      return;
    }
    const lower = word.toLowerCase();
    const items = candidates
      .filter((c) => c !== lower && c.startsWith(lower))
      .sort()
      .slice(0, 8);
    setAc(items.length ? { items, index: 0, start } : null);
  };

  const acceptAutocomplete = (choice: string) => {
    const ta = textareaRef.current;
    if (!ta || !ac) return;
    const pos = ta.selectionStart ?? 0;
    const next = code.slice(0, ac.start) + choice + code.slice(pos);
    onChange(next);
    const caret = ac.start + choice.length;
    requestAnimationFrame(() => {
      ta.setSelectionRange(caret, caret);
      updateCursorPos();
    });
    setAc(null);
  };

  const renameAtCaret = () => {
    const ta = textareaRef.current;
    if (!ta || readOnly) return;
    const { word } = identAround(ta.value, ta.selectionStart ?? 0);
    const sym = symbolByName.get(word.toUpperCase());
    if (!sym) {
      onStatus?.(`No symbol named "${word}" to rename (compile first).`);
      return;
    }
    const next = window.prompt(`Rename "${sym.name}" to:`, sym.name);
    if (!next || next === sym.name) return;
    if (!/^[A-Za-z_@?$][\w@?$]*$/.test(next)) {
      onStatus?.('Invalid identifier.');
      return;
    }
    const re = new RegExp(`\\b${sym.name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\b`, 'gi');
    onChange(code.replace(re, next));
    onStatus?.(`Renamed "${sym.name}" to "${next}".`);
  };

  const gotoDefAtCaret = () => {
    const ta = textareaRef.current;
    if (!ta) return;
    const { word } = identAround(ta.value, ta.selectionStart ?? 0);
    const sym = symbolByName.get(word.toUpperCase());
    if (sym && sym.line) jumpToEditorLine(sym.line);
    else onStatus?.(`No definition for "${word}" (compile first).`);
  };

  const errorMap = useMemo(() => {
    const map = new Map<number, AssemblerError[]>();
    for (const err of errors) {
      const list = map.get(err.line) ?? [];
      list.push(err);
      map.set(err.line, list);
    }
    return map;
  }, [errors]);

  const tokenizedLines = useMemo(() => lines.map((l) => tokenizeLine(l)), [lines]);

  const syncScroll = () => {
    const ta = textareaRef.current;
    if (!ta) return;
    if (preRef.current) {
      preRef.current.scrollTop = ta.scrollTop;
      preRef.current.scrollLeft = ta.scrollLeft;
    }
    if (gutterRef.current) {
      gutterRef.current.scrollTop = ta.scrollTop;
    }
    setScroll({ top: ta.scrollTop, left: ta.scrollLeft });
  };

  const updateCursorPos = () => {
    const ta = textareaRef.current;
    if (!ta) return;
    const pos = ta.selectionStart ?? 0;
    const before = ta.value.slice(0, pos);
    const split = before.split('\n');
    setCursorInfo({
      line: split.length,
      col: split[split.length - 1].length + 1,
    });
  };

  useEffect(() => {
    if (!jumpToLine || !textareaRef.current) return;
    const targetLine = Math.max(1, Math.min(lines.length, jumpToLine.line));
    let charIdx = 0;
    for (let i = 0; i < targetLine - 1; i++) {
      charIdx += lines[i].length + 1;
    }
    const ta = textareaRef.current;
    ta.focus();
    ta.setSelectionRange(charIdx, charIdx);
    ta.scrollTop = Math.max(0, (targetLine - 4) * lineHeight);
    syncScroll();
    updateCursorPos();
  }, [jumpToLine, lineHeight]);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    // Autocomplete navigation takes priority over Tab indentation.
    if (ac) {
      if (e.key === 'ArrowDown') { e.preventDefault(); setAc({ ...ac, index: (ac.index + 1) % ac.items.length }); return; }
      if (e.key === 'ArrowUp') { e.preventDefault(); setAc({ ...ac, index: (ac.index - 1 + ac.items.length) % ac.items.length }); return; }
      if (e.key === 'Enter' || e.key === 'Tab') { e.preventDefault(); acceptAutocomplete(ac.items[ac.index]); return; }
      if (e.key === 'Escape') { e.preventDefault(); setAc(null); return; }
    }
    if (e.key === 'F12') {
      e.preventDefault();
      gotoDefAtCaret();
      return;
    }
    if (e.key === 'F2' && !e.ctrlKey) {
      e.preventDefault();
      renameAtCaret();
      return;
    }
    if (e.altKey && e.shiftKey && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      onChange(formatAsm(code));
      onStatus?.('Formatted source.');
      return;
    }
    if (e.key === 'F5') {
      e.preventDefault();
      onEmulate?.();
      return;
    }
    if (e.key === 'F7') {
      e.preventDefault();
      onCompile?.();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
      e.preventDefault();
      onSave?.();
      return;
    }
    if (e.ctrlKey && e.key === 'F2') {
      e.preventDefault();
      onToggleBookmark?.(cursorInfo.line);
      return;
    }

    if (e.key === 'Tab' && !readOnly) {
      e.preventDefault();
      const ta = e.currentTarget;
      const start = ta.selectionStart;
      const end = ta.selectionEnd;

      if (start === end && !e.shiftKey) {
        // Snippet expansion: the line so far is a single trigger word.
        const lineStart0 = code.lastIndexOf('\n', start - 1) + 1;
        const prefix = code.slice(lineStart0, start);
        const indent = prefix.match(/^\s*/)?.[0] ?? '';
        const trig = prefix.trim().toLowerCase();
        const tmpl = SNIPPETS[trig];
        if (tmpl) {
          const body = tmpl.replace(/\n/g, '\n' + indent);
          const caretMark = body.indexOf('|');
          const inserted = body.replace('|', '');
          const next = code.slice(0, lineStart0) + indent + inserted + code.slice(start);
          onChange(next);
          const caret = lineStart0 + indent.length + (caretMark >= 0 ? caretMark : inserted.length);
          requestAnimationFrame(() => {
            ta.selectionStart = ta.selectionEnd = caret;
            updateCursorPos();
          });
          return;
        }
        const next = code.slice(0, start) + '    ' + code.slice(end);
        onChange(next);
        requestAnimationFrame(() => {
          ta.selectionStart = ta.selectionEnd = start + 4;
          updateCursorPos();
        });
        return;
      }

      const lineStart = code.lastIndexOf('\n', start - 1) + 1;
      const lineEndIdx = code.indexOf('\n', end);
      const blockEnd = lineEndIdx === -1 ? code.length : lineEndIdx;
      const selectedBlock = code.slice(lineStart, blockEnd);
      const blockLines = selectedBlock.split('\n');

      let deltaStart = 0;
      let deltaTotal = 0;
      const updatedLines = blockLines.map((ln, idx) => {
        if (e.shiftKey) {
          const match = ln.match(/^ {1,4}/);
          const removed = match ? match[0].length : 0;
          if (idx === 0) deltaStart = -removed;
          deltaTotal -= removed;
          return ln.slice(removed);
        } else {
          if (idx === 0) deltaStart = 4;
          deltaTotal += 4;
          return '    ' + ln;
        }
      });

      const next = code.slice(0, lineStart) + updatedLines.join('\n') + code.slice(blockEnd);
      onChange(next);
      requestAnimationFrame(() => {
        ta.selectionStart = Math.max(lineStart, start + deltaStart);
        ta.selectionEnd = Math.max(ta.selectionStart, end + deltaTotal);
        updateCursorPos();
      });
    }
  };

  const lineCountDigits = Math.max(3, String(lines.length).length);
  const gutterWidthPx = lineCountDigits * 8 + 26;

  return (
    <div
      className="win32-sunken flex flex-col h-full w-full overflow-hidden"
      style={{ backgroundColor: 'var(--bg-surface)' }}
    >
      {/* Main CodeMax Editor Surface */}
      <div className="relative flex-1 flex min-h-0 overflow-hidden">
        {/* Classic Grey Line-Number Gutter */}
        {showLineNumbers && (
          <div
            ref={gutterRef}
            style={{
              width: `${gutterWidthPx}px`,
              backgroundColor: isClassic ? '#e4e2da' : 'var(--bg-panel)',
              borderColor: isClassic ? '#a0a0a0' : 'var(--border-main)',
              fontSize: `${Math.max(11, fontSize - 1)}px`,
              lineHeight: `${lineHeight}px`,
            }}
            className="shrink-0 border-r overflow-hidden select-none py-2 font-mono"
          >
            {lines.map((_, idx) => {
              const lineNum = idx + 1;
              const lineErrs = errorMap.get(lineNum);
              const hasErr = lineErrs?.some((e) => e.severity === 'error');
              const hasWarn = !hasErr && lineErrs?.some((e) => e.severity === 'warning');
              const isActive = activeLine === lineNum;
              const isCursor = cursorInfo.line === lineNum;
              const isBookmarked = bookmarks?.has(lineNum) ?? false;

              return (
                <div
                  key={lineNum}
                  onClick={() => onToggleBookmark?.(lineNum)}
                  title={
                    lineErrs
                      ? lineErrs.map((e) => e.message).join('\n')
                      : 'Click gutter to toggle bookmark (Ctrl+F2)'
                  }
                  style={{ height: `${lineHeight}px` }}
                  className={`flex items-center justify-end gap-1 pr-1.5 cursor-pointer ${
                    hasErr
                      ? isClassic
                        ? 'bg-[#ffcccc] text-[#900000] font-bold'
                        : 'bg-red-500/20 text-red-300 font-bold'
                      : isActive
                      ? isClassic
                        ? 'bg-[#ffff00] text-black font-bold'
                        : 'bg-amber-500/25 text-amber-300 font-bold'
                      : isCursor
                      ? isClassic
                        ? 'text-black font-bold'
                        : 'text-slate-200 font-semibold'
                      : 'text-[#606060]'
                  }`}
                >
                  <span className="w-3 flex items-center justify-center">
                    {hasErr ? (
                      <AlertCircle className="w-3 h-3 text-red-600" />
                    ) : hasWarn ? (
                      <AlertTriangle className="w-3 h-3 text-amber-600" />
                    ) : isBookmarked ? (
                      <span className="inline-block w-2.5 h-2 rounded-[1px] bg-[#0080c0] border border-[#004080]" />
                    ) : isActive ? (
                      <span className="text-[9px] text-black">▶</span>
                    ) : null}
                  </span>
                  <span>{lineNum}</span>
                </div>
              );
            })}
          </div>
        )}

        {/* Overlay + Textarea Stack */}
        <div className="relative flex-1 min-w-0 overflow-hidden">
          <pre
            ref={preRef}
            aria-hidden="true"
            className="absolute inset-0 m-0 py-2 px-2.5 font-mono overflow-hidden pointer-events-none whitespace-pre"
            style={{
              tabSize: 4,
              fontSize: `${fontSize}px`,
              lineHeight: `${lineHeight}px`,
            }}
          >
            {tokenizedLines.map((spans, idx) => {
              const lineNum = idx + 1;
              const lineErrs = errorMap.get(lineNum);
              const hasErr = lineErrs?.some((e) => e.severity === 'error');
              const isActive = activeLine === lineNum;
              const isCursor = cursorInfo.line === lineNum;

              return (
                <div
                  key={lineNum}
                  style={{ height: `${lineHeight}px` }}
                  className={
                    hasErr
                      ? isClassic
                        ? 'bg-[#ffe6e6]'
                        : 'bg-red-500/15'
                      : isActive
                      ? isClassic
                        ? 'bg-[#ffff99]'
                        : 'bg-amber-400/15'
                      : isCursor
                      ? isClassic
                        ? 'bg-[#f4f6ff]'
                        : 'bg-white/[0.03]'
                      : ''
                  }
                >
                  {spans.length === 0 ? (
                    ' '
                  ) : (
                    spans.map((tok, tIdx) => (
                      <span key={tIdx} className={tokenClass(tok.kind, isClassic)}>
                        {tok.text}
                      </span>
                    ))
                  )}
                  {isCursor && !ac && (() => {
                    const hint = lineHint(lines[idx]);
                    return hint ? (
                      <span style={{ color: isClassic ? '#9a9a9a' : '#64748b', fontStyle: 'italic' }}>
                        {'      ; '}{hint}
                      </span>
                    ) : null;
                  })()}
                </div>
              );
            })}
          </pre>

          <textarea
            ref={textareaRef}
            value={code}
            readOnly={readOnly}
            onChange={(e) => {
              onChange(e.target.value);
              updateCursorPos();
              refreshAutocomplete(e.target);
            }}
            onScroll={() => { syncScroll(); setAc(null); }}
            onClick={(e) => { updateCursorPos(); refreshAutocomplete(e.currentTarget); }}
            onKeyUp={(e) => {
              updateCursorPos();
              if (['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) refreshAutocomplete(e.currentTarget);
            }}
            onBlur={() => setTimeout(() => setAc(null), 120)}
            onKeyDown={handleKeyDown}
            spellCheck={false}
            autoCapitalize="off"
            autoComplete="off"
            autoCorrect="off"
            wrap="off"
            aria-label="8086 Assembly Source Editor"
            style={{
              tabSize: 4,
              fontSize: `${fontSize}px`,
              lineHeight: `${lineHeight}px`,
              caretColor: isClassic ? '#000000' : '#f8fafc',
              color: 'transparent',
              background: 'transparent',
            }}
            className="relative z-10 w-full h-full resize-none border-0 outline-none py-2 px-2.5 font-mono overflow-auto whitespace-pre selection:bg-[#0a246a]/30"
          />

          {/* Autocomplete popup, anchored under the word being typed */}
          {ac &&
            (() => {
              const before = code.slice(0, ac.start);
              const split = before.split('\n');
              const col = split[split.length - 1].length;
              const left = Math.max(2, 10 + col * charWidth - scroll.left);
              const top = 8 + split.length * lineHeight - scroll.top;
              return (
                <ul
                  className="win32-raised absolute z-30 py-0.5 text-[12px] font-mono shadow-md"
                  style={{ left, top, minWidth: 140, maxHeight: 180, overflowY: 'auto', backgroundColor: 'var(--bg-panel)' }}
                >
                  {ac.items.map((it, i) => {
                    const sym = symbolByName.get(it.toUpperCase());
                    const tag = sym ? sym.kind : REGISTERS.has(it) ? 'reg' : DIRECTIVES.has(it) ? 'dir' : 'ins';
                    return (
                      <li
                        key={it}
                        onMouseDown={(e) => { e.preventDefault(); acceptAutocomplete(it); }}
                        className={`flex items-center justify-between gap-3 px-2 py-[1px] cursor-pointer ${
                          i === ac.index ? 'bg-[#0a246a] text-white' : ''
                        }`}
                      >
                        <span>{it}</span>
                        <span className={i === ac.index ? 'text-blue-100' : 'text-[#808080]'} style={{ fontSize: 10 }}>{tag}</span>
                      </li>
                    );
                  })}
                </ul>
              );
            })()}
        </div>
      </div>

      {/* Assembler Errors / Warnings Strip */}
      {errors.length > 0 && (
        <div
          className="max-h-24 overflow-y-auto border-t px-2 py-1 text-[11px] font-mono space-y-0.5 shrink-0"
          style={{
            backgroundColor: isClassic ? '#fff4f4' : '#1b1116',
            borderColor: 'var(--border-main)',
          }}
        >
          {errors.map((err, i) => (
            <button
              key={i}
              type="button"
              onClick={() => {
                if (!textareaRef.current) return;
                const targetLine = Math.max(1, Math.min(lines.length, err.line));
                let charIdx = 0;
                for (let l = 0; l < targetLine - 1; l++) charIdx += lines[l].length + 1;
                const ta = textareaRef.current;
                ta.focus();
                ta.setSelectionRange(charIdx, charIdx);
                ta.scrollTop = Math.max(0, (targetLine - 4) * lineHeight);
                syncScroll();
                updateCursorPos();
              }}
              className="w-full text-left flex items-center gap-1.5 px-1 py-0.5 border-0 bg-transparent cursor-pointer hover:underline"
              style={{
                color:
                  err.severity === 'error'
                    ? isClassic
                      ? '#b00000'
                      : '#fca5a5'
                    : isClassic
                    ? '#805000'
                    : '#fcd34d',
              }}
            >
              {err.severity === 'error' ? (
                <AlertCircle className="w-3 h-3 shrink-0" />
              ) : (
                <AlertTriangle className="w-3 h-3 shrink-0" />
              )}
              <span className="font-bold shrink-0">({err.line})</span>
              <span className="truncate">{err.message}</span>
            </button>
          ))}
        </div>
      )}

      {/* Classic Editor Footer Bar */}
      <div
        className="flex items-center justify-between px-2 py-0.5 border-t text-[10.5px] font-mono select-none shrink-0"
        style={{
          backgroundColor: 'var(--bg-face)',
          borderColor: 'var(--border-main)',
          color: 'var(--text-main)',
        }}
      >
        <div className="flex items-center gap-3">
          <span>
            line: {cursorInfo.line}  col: {cursorInfo.col}
          </span>
          <span style={{ color: 'var(--text-muted)' }}>total lines: {lines.length}</span>
        </div>
        <div className="flex items-center gap-3" style={{ color: 'var(--text-muted)' }}>
          <span>F7: compile</span>
          <span>F5: emulate</span>
          <span>F12: go to def</span>
          <span>F2: rename</span>
          <span>Alt+Shift+F: format</span>
        </div>
      </div>
    </div>
  );
};
