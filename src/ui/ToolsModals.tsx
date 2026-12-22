import React, { useMemo, useState } from 'react';
import {
  BookOpen,
  Calculator,
  Check,
  Copy,
  Cpu,
  FilePlus2,
  FolderOpen,
  Info,
  Play,
  Search,
  Settings,
  Sliders,
  Table2,
} from 'lucide-react';
import { ASM_TEMPLATES, type AsmTemplate } from '../data/templates';
import { ASM_EXAMPLES, type AsmExample } from '../data/examples';
import { INSTRUCTION_DOCS, INTERRUPT_DOCS, VIRTUAL_DEVICE_PORTS } from '../data/reference';
import helpIndex from '../data/help_index.json';
import { cp437ToChar } from '../core/palettes';
import { FLAG_MASKS, hex2, hex4 } from '../core/types';
import type { RustHealthStatus } from './rustBackend';

export type ActiveModalKind =
  | null
  | 'templates'
  | 'examples'
  | 'calculator'
  | 'converter'
  | 'ascii'
  | 'options'
  | 'reference'
  | 'about'
  | 'welcome'
  | 'flag_analyzer';

interface ModalShellProps {
  title: string;
  icon: React.ReactNode;
  onClose: () => void;
  wide?: boolean;
  children: React.ReactNode;
}

const ModalShell: React.FC<ModalShellProps> = ({ title, icon, onClose, wide = false, children }) => (
  <div
    className="fixed inset-0 z-50 bg-black/45 flex items-center justify-center p-4"
    onMouseDown={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
  >
    <div
      className={`win32-raised flex flex-col max-h-[86vh] w-full ${
        wide ? 'max-w-4xl' : 'max-w-xl'
      } overflow-hidden shadow-2xl`}
      style={{
        backgroundColor: 'var(--bg-panel)',
        color: 'var(--text-main)',
      }}
    >
      {/* Classic Win32 Dialog Titlebar */}
      <div className="win32-titlebar flex items-center justify-between px-2 py-1 shrink-0">
        <div className="flex items-center gap-1.5 min-w-0">
          {icon}
          <span className="truncate">{title}</span>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="win32-winbtn shrink-0"
          aria-label="Close dialog"
          title="Close"
        >
          ×
        </button>
      </div>
      <div className="flex-1 min-h-0 overflow-hidden flex flex-col">{children}</div>
    </div>
  </div>
);

// ============================================================================
// 1. Templates Modal (frmChooseTemplate)
// ============================================================================

export const TemplatesModal: React.FC<{
  onClose: () => void;
  onSelect: (tpl: AsmTemplate) => void;
}> = ({ onClose, onSelect }) => {
  const [selected, setSelected] = useState<AsmTemplate>(ASM_TEMPLATES[0]);

  return (
    <ModalShell
      title="choose code template"
      icon={<FilePlus2 className="w-3.5 h-3.5 text-white" />}
      onClose={onClose}
      wide
    >
      <div className="flex-1 min-h-0 grid grid-cols-1 md:grid-cols-[240px_1fr] gap-2 p-2">
        <div
          className="win32-sunken p-1 space-y-0.5 overflow-y-auto"
          style={{ backgroundColor: 'var(--bg-surface)' }}
        >
          {ASM_TEMPLATES.map((tpl) => {
            const active = selected.id === tpl.id;
            return (
              <button
                key={tpl.id}
                type="button"
                onClick={() => setSelected(tpl)}
                onDoubleClick={() => {
                  onSelect(tpl);
                  onClose();
                }}
                style={{
                  backgroundColor: active ? 'var(--accent)' : 'transparent',
                  color: active ? '#ffffff' : 'var(--text-main)',
                }}
                className="w-full text-left px-2 py-1.5 border-0 cursor-pointer"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-bold text-[11px]">{tpl.name}</span>
                  <span className="text-[10px] font-mono uppercase opacity-85">.{tpl.format}</span>
                </div>
                <p className="text-[10px] mt-0.5 opacity-80 leading-snug">{tpl.description}</p>
              </button>
            );
          })}
        </div>

        <div className="flex flex-col min-h-0 gap-2">
          <pre
            className="win32-sunken flex-1 overflow-auto p-2 m-0 font-mono text-[12px] leading-relaxed"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
          >
            {selected.code || '; (Empty workspace)'}
          </pre>
          <div className="flex items-center justify-end gap-1.5 shrink-0">
            <button type="button" onClick={onClose} className="win32-btn px-4 py-1 text-[11px]">
              Cancel
            </button>
            <button
              type="button"
              onClick={() => {
                onSelect(selected);
                onClose();
              }}
              className="win32-btn px-4 py-1 text-[11px] font-bold"
            >
              OK
            </button>
          </div>
        </div>
      </div>
    </ModalShell>
  );
};

// ============================================================================
// 2. Examples Browser Modal
// ============================================================================

export const ExamplesModal: React.FC<{
  onClose: () => void;
  onLoad: (ex: AsmExample, emulateImmediately: boolean) => void;
}> = ({ onClose, onLoad }) => {
  const [search, setSearch] = useState('');
  const [selected, setSelected] = useState<AsmExample>(ASM_EXAMPLES[0]);

  const categories = useMemo(() => {
    const q = search.trim().toLowerCase();
    const filtered = ASM_EXAMPLES.filter(
      (ex) =>
        !q ||
        ex.name.toLowerCase().includes(q) ||
        ex.category.toLowerCase().includes(q) ||
        ex.description.toLowerCase().includes(q),
    );
    const map = new Map<string, AsmExample[]>();
    for (const ex of filtered) {
      const arr = map.get(ex.category) ?? [];
      arr.push(ex);
      map.set(ex.category, arr);
    }
    return Array.from(map.entries());
  }, [search]);

  return (
    <ModalShell
      title="code examples - RetroProc"
      icon={<FolderOpen className="w-3.5 h-3.5 text-white" />}
      onClose={onClose}
      wide
    >
      <div className="flex-1 min-h-0 grid grid-cols-1 md:grid-cols-[280px_1fr] gap-2 p-2">
        <div className="flex flex-col min-h-0 gap-1.5">
          <div
            className="win32-sunken flex items-center gap-1.5 px-1.5 py-0.5"
            style={{ backgroundColor: 'var(--bg-surface)' }}
          >
            <Search className="w-3 h-3 opacity-60" />
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="filter examples..."
              className="w-full bg-transparent text-[11px] outline-none"
              style={{ color: 'var(--text-main)' }}
            />
          </div>

          <div
            className="win32-sunken flex-1 overflow-y-auto p-1 space-y-2"
            style={{ backgroundColor: 'var(--bg-surface)' }}
          >
            {categories.map(([cat, items]) => (
              <div key={cat} className="space-y-0.5">
                <div
                  className="text-[10px] font-bold uppercase px-1.5 py-0.5"
                  style={{ color: 'var(--accent)' }}
                >
                  {cat}
                </div>
                {items.map((ex) => {
                  const active = selected.id === ex.id;
                  return (
                    <button
                      key={ex.id}
                      type="button"
                      onClick={() => setSelected(ex)}
                      onDoubleClick={() => {
                        onLoad(ex, true);
                        onClose();
                      }}
                      style={{
                        backgroundColor: active ? 'var(--accent)' : 'transparent',
                        color: active ? '#ffffff' : 'var(--text-main)',
                      }}
                      className="w-full text-left px-2 py-1 border-0 cursor-pointer"
                    >
                      <div className="font-bold text-[11px]">{ex.name}</div>
                      <div className="text-[10px] opacity-80 truncate">{ex.description}</div>
                    </button>
                  );
                })}
              </div>
            ))}
          </div>
        </div>

        <div className="flex flex-col min-h-0 gap-1.5">
          <div className="px-1 text-[11px]">
            <div className="font-bold">{selected.name}</div>
            <div className="text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
              {selected.description}
            </div>
          </div>

          <pre
            className="win32-sunken flex-1 overflow-auto p-2 m-0 font-mono text-[11.5px] leading-relaxed"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
          >
            {selected.code}
          </pre>

          <div className="flex items-center justify-end gap-1.5 shrink-0">
            <button type="button" onClick={onClose} className="win32-btn px-3 py-1 text-[11px]">
              Cancel
            </button>
            <button
              type="button"
              onClick={() => {
                onLoad(selected, false);
                onClose();
              }}
              className="win32-btn px-3 py-1 text-[11px]"
            >
              Load in Editor
            </button>
            <button
              type="button"
              onClick={() => {
                onLoad(selected, true);
                onClose();
              }}
              className="win32-btn px-3 py-1 text-[11px] font-bold inline-flex items-center gap-1"
            >
              <Play className="w-3 h-3" />
              Load & Emulate
            </button>
          </div>
        </div>
      </div>
    </ModalShell>
  );
};

// ============================================================================
// 3. Multi-Base Calculator Modal (frmEvaluator)
// ============================================================================

function evalAsmMathExpr(raw: string): { ok: true; value: number } | { ok: false; error: string } {
  const s = raw.trim();
  if (!s) return { ok: true, value: 0 };
  // Convert assembly literals (0Fh, 1010b, 77o) into JS numbers safely
  const normalized = s
    .replace(/\b0x([0-9a-f]+)\b/gi, (_, h) => String(parseInt(h, 16)))
    .replace(/\b([0-9][0-9a-f]*)h\b/gi, (_, h) => String(parseInt(h, 16)))
    .replace(/\b([01]+)b\b/gi, (_, b) => String(parseInt(b, 2)))
    .replace(/\b([0-7]+)[oq]\b/gi, (_, o) => String(parseInt(o, 8)));

  if (!/^[0-9+\-*/%&|^~<>()\s]+$/.test(normalized)) {
    return { ok: false, error: 'Allowed: numbers (dec, 0x/h, b, o) and + - * / % & | ^ ~ << >> ()' };
  }
  try {
    const fn = new Function(`return (${normalized});`);
    const res = fn();
    if (typeof res !== 'number' || !Number.isFinite(res)) {
      return { ok: false, error: 'Expression did not evaluate to a finite integer.' };
    }
    return { ok: true, value: Math.trunc(res) };
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : 'Syntax error' };
  }
}

export const CalculatorModal: React.FC<{ onClose: () => void }> = ({ onClose }) => {
  const [expr, setExpr] = useState('0FFh + 100 - (1010b << 2)');
  const result = useMemo(() => evalAsmMathExpr(expr), [expr]);

  const val = result.ok ? result.value : 0;
  const u16 = val & 0xffff;
  const s16 = u16 > 0x7fff ? u16 - 0x10000 : u16;
  const u8 = val & 0xff;
  const s8 = u8 > 0x7f ? u8 - 256 : u8;

  return (
    <ModalShell
      title="calculator - expression evaluator"
      icon={<Calculator className="w-3.5 h-3.5 text-white" />}
      onClose={onClose}
    >
      <div className="p-3 space-y-2.5 text-[11px] font-mono">
        <div className="space-y-1">
          <label className="block" style={{ color: 'var(--text-muted)' }}>
            Expression (supports hex 0FFh/0xFF, bin 1010b, oct 77o, ~, *, /, %, +, -, &lt;&lt;, &gt;&gt;):
          </label>
          <input
            value={expr}
            onChange={(e) => setExpr(e.target.value)}
            className="win32-sunken w-full px-2 py-1 text-[12px] outline-none"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
          />
        </div>

        <div className="flex flex-wrap gap-1">
          {['0x100 + 0x20', '0FFFFh - 10', '10110011b & 0F0h', '1 << 12', '~0AAh & 0FFh'].map((ex) => (
            <button
              key={ex}
              type="button"
              onClick={() => setExpr(ex)}
              className="win32-btn px-1.5 py-0.5 text-[10px]"
            >
              {ex}
            </button>
          ))}
        </div>

        {!result.ok ? (
          <div className="win32-sunken p-2 text-red-700 bg-[#fff0f0]">{result.error}</div>
        ) : (
          <div className="win32-groupbox space-y-1.5">
            <span className="win32-groupbox-legend">result</span>
            <div className="grid grid-cols-[110px_1fr] gap-1 items-center">
              <span>Decimal (raw):</span>
              <div className="win32-sunken px-2 py-0.5 font-bold" style={{ backgroundColor: 'var(--bg-surface)' }}>
                {val}
              </div>
              <span>Hex 16-bit:</span>
              <div className="win32-sunken px-2 py-0.5 font-bold" style={{ backgroundColor: 'var(--bg-surface)' }}>
                {hex4(u16)}h (unsigned: {u16}, signed: {s16})
              </div>
              <span>Hex 8-bit:</span>
              <div className="win32-sunken px-2 py-0.5" style={{ backgroundColor: 'var(--bg-surface)' }}>
                {hex2(u8)}h (unsigned: {u8}, signed: {s8})
              </div>
              <span>Binary 16-bit:</span>
              <div className="win32-sunken px-2 py-0.5" style={{ backgroundColor: 'var(--bg-surface)' }}>
                {u16.toString(2).padStart(16, '0').replace(/(.{4})/g, '$1 ').trim()}b
              </div>
              <span>Octal:</span>
              <div className="win32-sunken px-2 py-0.5" style={{ backgroundColor: 'var(--bg-surface)' }}>
                {u16.toString(8)}o
              </div>
            </div>
          </div>
        )}

        <div className="flex justify-end pt-1">
          <button type="button" onClick={onClose} className="win32-btn px-4 py-1 text-[11px]">
            Close
          </button>
        </div>
      </div>
    </ModalShell>
  );
};

// ============================================================================
// 4. Base Converter Modal (frmBaseConvertor)
// ============================================================================

export const BaseConverterModal: React.FC<{ onClose: () => void }> = ({ onClose }) => {
  const [val, setVal] = useState(0x0041);

  const u16 = val & 0xffff;
  const s16 = u16 > 0x7fff ? u16 - 0x10000 : u16;
  const u8 = u16 & 0xff;
  const s8 = u8 > 0x7f ? u8 - 256 : u8;

  const toggleBit = (bit: number) => {
    setVal((prev) => (prev ^ (1 << bit)) & 0xffff);
  };

  return (
    <ModalShell
      title="base convertor"
      icon={<Calculator className="w-3.5 h-3.5 text-white" />}
      onClose={onClose}
    >
      <div className="p-3 space-y-2.5 overflow-y-auto text-[11px] font-mono">
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
          <label className="space-y-0.5">
            <span style={{ color: 'var(--text-muted)' }}>Hexadecimal (0000..FFFF):</span>
            <input
              value={hex4(u16)}
              onChange={(e) => {
                const n = parseInt(e.target.value.replace(/[^0-9a-fA-F]/g, ''), 16);
                if (!Number.isNaN(n)) setVal(n & 0xffff);
                else if (e.target.value === '') setVal(0);
              }}
              className="win32-sunken w-full px-2 py-1 outline-none"
              style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
            />
          </label>

          <label className="space-y-0.5">
            <span style={{ color: 'var(--text-muted)' }}>Unsigned Decimal (0..65535):</span>
            <input
              value={String(u16)}
              onChange={(e) => {
                const n = parseInt(e.target.value, 10);
                if (!Number.isNaN(n)) setVal(n & 0xffff);
                else if (e.target.value === '') setVal(0);
              }}
              className="win32-sunken w-full px-2 py-1 outline-none"
              style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
            />
          </label>

          <label className="space-y-0.5">
            <span style={{ color: 'var(--text-muted)' }}>Signed 16-bit (-32768..32767):</span>
            <input
              value={String(s16)}
              onChange={(e) => {
                if (e.target.value === '-' || e.target.value === '') return;
                const n = parseInt(e.target.value, 10);
                if (!Number.isNaN(n)) setVal(n & 0xffff);
              }}
              className="win32-sunken w-full px-2 py-1 outline-none"
              style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
            />
          </label>

          <label className="space-y-0.5">
            <span style={{ color: 'var(--text-muted)' }}>Octal:</span>
            <input
              value={u16.toString(8)}
              onChange={(e) => {
                const n = parseInt(e.target.value.replace(/[^0-7]/g, ''), 8);
                if (!Number.isNaN(n)) setVal(n & 0xffff);
                else if (e.target.value === '') setVal(0);
              }}
              className="win32-sunken w-full px-2 py-1 outline-none"
              style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
            />
          </label>
        </div>

        <div className="win32-groupbox space-y-1.5">
          <span className="win32-groupbox-legend">binary 16-bit (click bits)</span>
          <div className="grid grid-cols-8 sm:grid-cols-16 gap-0.5">
            {Array.from({ length: 16 }, (_, idx) => {
              const bit = 15 - idx;
              const on = ((u16 >> bit) & 1) === 1;
              return (
                <button
                  key={bit}
                  type="button"
                  onClick={() => toggleBit(bit)}
                  className={`win32-btn flex flex-col items-center py-0.5 ${
                    on ? 'win32-btn-active font-bold' : ''
                  }`}
                  style={{
                    color: on ? 'var(--accent)' : 'var(--text-muted)',
                  }}
                >
                  <span className="text-[8px] opacity-75">{bit}</span>
                  <span className="text-[11px]">{on ? '1' : '0'}</span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="grid grid-cols-3 gap-1.5 text-center">
          <div className="win32-sunken p-1.5" style={{ backgroundColor: 'var(--bg-surface)' }}>
            <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
              High : Low
            </div>
            <div className="text-[12px] font-bold">
              {hex2(u16 >> 8)}h : {hex2(u8)}h
            </div>
          </div>
          <div className="win32-sunken p-1.5" style={{ backgroundColor: 'var(--bg-surface)' }}>
            <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
              Low Byte (U/S)
            </div>
            <div className="text-[12px] font-bold">
              {u8} / {s8}
            </div>
          </div>
          <div className="win32-sunken p-1.5" style={{ backgroundColor: 'var(--bg-surface)' }}>
            <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
              ASCII / CP437
            </div>
            <div className="text-[12px] font-bold">'{cp437ToChar(u8)}'</div>
          </div>
        </div>
      </div>
    </ModalShell>
  );
};

// ============================================================================
// 5. ASCII Codes Table Modal (frmASCII_CHARS)
// ============================================================================

const CONTROL_NAMES: Record<number, string> = {
  0: 'NUL', 1: 'SOH', 2: 'STX', 3: 'ETX', 4: 'EOT', 5: 'ENQ', 6: 'ACK', 7: 'BEL',
  8: 'BS', 9: 'TAB', 10: 'LF', 11: 'VT', 12: 'FF', 13: 'CR', 14: 'SO', 15: 'SI',
  16: 'DLE', 17: 'DC1', 18: 'DC2', 19: 'DC3', 20: 'DC4', 21: 'NAK', 22: 'SYN', 23: 'ETB',
  24: 'CAN', 25: 'EM', 26: 'SUB', 27: 'ESC', 28: 'FS', 29: 'GS', 30: 'RS', 31: 'US',
  32: 'SPACE', 127: 'DEL',
};

export const AsciiTableModal: React.FC<{ onClose: () => void }> = ({ onClose }) => {
  const [filter, setFilter] = useState('');
  const [copiedCode, setCopiedCode] = useState<number | null>(null);

  const rows = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const list: Array<{ code: number; char: string; desc: string }> = [];
    for (let i = 0; i < 256; i++) {
      const char = cp437ToChar(i);
      const desc =
        CONTROL_NAMES[i] ??
        (i < 127 ? `ASCII '${char}'` : `CP437 Extended 0x${hex2(i)}`);
      if (
        !q ||
        String(i).includes(q) ||
        hex2(i).toLowerCase().includes(q) ||
        char.toLowerCase().includes(q) ||
        desc.toLowerCase().includes(q)
      ) {
        list.push({ code: i, char, desc });
      }
    }
    return list;
  }, [filter]);

  return (
    <ModalShell
      title="ascii codes (0..255)"
      icon={<Table2 className="w-3.5 h-3.5 text-white" />}
      onClose={onClose}
      wide
    >
      <div className="p-2 flex flex-col gap-1.5 flex-1 min-h-0">
        <div className="flex items-center gap-2 shrink-0">
          <div
            className="win32-sunken flex-1 flex items-center gap-1.5 px-1.5 py-0.5"
            style={{ backgroundColor: 'var(--bg-surface)' }}
          >
            <Search className="w-3 h-3 opacity-60" />
            <input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Filter by decimal, hex, char, or control name (e.g. CR, 0D, 65)..."
              className="flex-1 bg-transparent text-[11px] outline-none"
              style={{ color: 'var(--text-main)' }}
            />
          </div>
          <span className="text-[11px] font-mono" style={{ color: 'var(--text-muted)' }}>
            {rows.length} chars
          </span>
        </div>

        <div className="win32-sunken flex-1 overflow-auto p-1" style={{ backgroundColor: 'var(--bg-surface)' }}>
          <table className="w-full text-left border-collapse font-mono text-[11px]">
            <thead>
              <tr
                className="border-b"
                style={{ borderColor: 'var(--border-main)', backgroundColor: 'var(--bg-face)' }}
              >
                <th className="py-1 px-2">Dec</th>
                <th className="py-1 px-2">Hex</th>
                <th className="py-1 px-2">Bin</th>
                <th className="py-1 px-2">Char</th>
                <th className="py-1 px-2">Description</th>
                <th className="py-1 px-2 text-right">Copy</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.code} className="border-b border-black/10">
                  <td className="py-0.5 px-2">{r.code}</td>
                  <td className="py-0.5 px-2 font-bold" style={{ color: 'var(--accent)' }}>
                    {hex2(r.code)}h
                  </td>
                  <td className="py-0.5 px-2" style={{ color: 'var(--text-muted)' }}>
                    {r.code.toString(2).padStart(8, '0')}
                  </td>
                  <td className="py-0.5 px-2 font-bold text-[13px]">{r.char}</td>
                  <td className="py-0.5 px-2">{r.desc}</td>
                  <td className="py-0.5 px-2 text-right">
                    <button
                      type="button"
                      onClick={() => {
                        navigator.clipboard?.writeText(`0${hex2(r.code)}h`);
                        setCopiedCode(r.code);
                        window.setTimeout(() => setCopiedCode(null), 1200);
                      }}
                      className="win32-btn inline-flex items-center gap-1 px-1.5 py-0.5 text-[10px]"
                    >
                      {copiedCode === r.code ? (
                        <>
                          <Check className="w-2.5 h-2.5" />
                          copied
                        </>
                      ) : (
                        <>
                          <Copy className="w-2.5 h-2.5" />
                          hex
                        </>
                      )}
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </ModalShell>
  );
};

// ============================================================================
// 6. Options Modal (frmOptions)
// ============================================================================

export const OptionsModal: React.FC<{
  onClose: () => void;
  theme: 'studio' | 'classic';
  onChangeTheme: (t: 'studio' | 'classic') => void;
  showLineNumbers: boolean;
  onChangeShowLineNumbers: (v: boolean) => void;
  fontSize: number;
  onChangeFontSize: (v: number) => void;
  rustHealth: RustHealthStatus;
  onRecheckRust: () => void;
}> = ({
  onClose,
  theme,
  onChangeTheme,
  showLineNumbers,
  onChangeShowLineNumbers,
  fontSize,
  onChangeFontSize,
  rustHealth,
  onRecheckRust,
}) => (
  <ModalShell
    title="options - RetroProc"
    icon={<Settings className="w-3.5 h-3.5 text-white" />}
    onClose={onClose}
  >
    <div className="p-3 space-y-3 text-[11px]">
      <div className="win32-groupbox space-y-2">
        <span className="win32-groupbox-legend">appearance</span>
        <div className="flex items-center gap-4">
          <label className="inline-flex items-center gap-1.5 cursor-pointer">
            <input
              type="radio"
              name="emu_theme"
              checked={theme === 'classic'}
              onChange={() => onChangeTheme('classic')}
            />
            <span className="font-bold">Classic Win32 (RetroProc Native)</span>
          </label>
          <label className="inline-flex items-center gap-1.5 cursor-pointer">
            <input
              type="radio"
              name="emu_theme"
              checked={theme === 'studio'}
              onChange={() => onChangeTheme('studio')}
            />
            <span>Dark Studio</span>
          </label>
        </div>
      </div>

      <div className="win32-groupbox space-y-2">
        <span className="win32-groupbox-legend">editor settings</span>
        <label className="flex items-center gap-2 cursor-pointer">
          <input
            type="checkbox"
            checked={showLineNumbers}
            onChange={(e) => onChangeShowLineNumbers(e.target.checked)}
          />
          <span>Show line numbers in editor gutter</span>
        </label>
        <div className="flex items-center gap-2">
          <span>Editor font size:</span>
          <input
            type="range"
            min={11}
            max={18}
            value={fontSize}
            onChange={(e) => onChangeFontSize(Number(e.target.value))}
          />
          <span className="font-mono font-bold">{fontSize}px</span>
        </div>
      </div>

      <div className="win32-groupbox space-y-1.5">
        <span className="win32-groupbox-legend">native rust backend (/api/health)</span>
        <div className="flex items-center justify-between gap-2 font-mono">
          <span>
            Status:{' '}
            <strong style={{ color: rustHealth.online ? '#008000' : '#804000' }}>
              {rustHealth.online
                ? `ONLINE (${rustHealth.engine}, ${rustHealth.latencyMs ?? 1}ms)`
                : 'OFFLINE (using embedded JS 8086 engine)'}
            </strong>
          </span>
          <button type="button" onClick={onRecheckRust} className="win32-btn px-2 py-0.5 text-[10px]">
            probe /api/health
          </button>
        </div>
      </div>

      <div className="flex justify-end">
        <button type="button" onClick={onClose} className="win32-btn px-4 py-1 text-[11px] font-bold">
          OK
        </button>
      </div>
    </div>
  </ModalShell>
);

// ============================================================================
// 7. Reference & Help Modal
// ============================================================================

export const ReferenceModal: React.FC<{
  onClose: () => void;
  onLoadCode?: (code: string, name?: string) => void;
}> = ({ onClose, onLoadCode }) => {
  const [tab, setTab] = useState<'docs' | 'inst' | 'int' | 'dev' | 'keys'>('docs');
  const [query, setQuery] = useState('');
  const [docCategory, setDocCategory] = useState<string>('all');
  const [selectedDocId, setSelectedDocId] = useState<string>(
    helpIndex.documents[0]?.id ?? '',
  );
  const q = query.trim().toLowerCase();

  const filteredDocs = useMemo(() => {
    return helpIndex.documents.filter((d) => {
      if (docCategory !== 'all' && d.category !== docCategory) return false;
      if (!q) return true;
      return (
        d.title_en.toLowerCase().includes(q) ||
        d.title_tr.toLowerCase().includes(q) ||
        d.summary_en.toLowerCase().includes(q) ||
        d.summary_tr.toLowerCase().includes(q) ||
        d.category.toLowerCase().includes(q)
      );
    });
  }, [docCategory, q]);

  const activeDoc =
    filteredDocs.find((d) => d.id === selectedDocId) ?? filteredDocs[0] ?? null;

  return (
    <ModalShell
      title="documentation and tutorials - 8086 reference"
      icon={<BookOpen className="w-3.5 h-3.5 text-white" />}
      onClose={onClose}
      wide
    >
      <div className="p-2 flex flex-col gap-1.5 flex-1 min-h-0">
        <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
          <div className="flex items-center gap-1">
            {([
              { id: 'docs', label: `Help Docs (${helpIndex.total_documents})` },
              { id: 'inst', label: 'Instructions' },
              { id: 'int', label: 'BIOS / DOS Interrupts' },
              { id: 'dev', label: 'Virtual Devices' },
              { id: 'keys', label: 'Shortcuts' },
            ] as const).map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => setTab(t.id)}
                className={`win32-btn px-2.5 py-0.5 text-[11px] ${
                  tab === t.id ? 'win32-btn-active font-bold' : ''
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>

          {tab !== 'keys' && (
            <div
              className="win32-sunken flex items-center gap-1.5 px-1.5 py-0.5"
              style={{ backgroundColor: 'var(--bg-surface)' }}
            >
              <Search className="w-3 h-3 opacity-60" />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="search..."
                className="bg-transparent text-[11px] outline-none w-40"
                style={{ color: 'var(--text-main)' }}
              />
            </div>
          )}
        </div>

        <div className="win32-sunken flex-1 overflow-auto p-2" style={{ backgroundColor: 'var(--bg-surface)' }}>
          {tab === 'docs' && (
            <div className="flex flex-col gap-2 h-full min-h-[340px]">
              <div className="flex flex-wrap items-center gap-1 shrink-0">
                {['all', ...Object.keys(helpIndex.categories)].map((cat) => (
                  <button
                    key={cat}
                    type="button"
                    onClick={() => setDocCategory(cat)}
                    className={`win32-btn px-2 py-0.5 text-[10px] ${
                      docCategory === cat ? 'win32-btn-active font-bold' : ''
                    }`}
                  >
                    {cat === 'all'
                      ? `All (${helpIndex.total_documents})`
                      : `${cat} (${helpIndex.categories[cat as keyof typeof helpIndex.categories]})`}
                  </button>
                ))}
              </div>
              <div className="grid grid-cols-12 gap-2 flex-1 min-h-0">
                <div className="col-span-5 win32-sunken overflow-auto p-1 space-y-0.5">
                  {filteredDocs.map((d) => (
                    <button
                      key={d.id}
                      type="button"
                      onClick={() => setSelectedDocId(d.id)}
                      className={`w-full text-left px-1.5 py-1 text-[11px] border-b border-black/5 ${
                        activeDoc?.id === d.id ? 'font-bold' : ''
                      }`}
                      style={{
                        backgroundColor:
                          activeDoc?.id === d.id ? 'var(--accent)' : 'transparent',
                        color: activeDoc?.id === d.id ? '#fff' : 'var(--text-main)',
                      }}
                    >
                      <div className="truncate">{d.title_en}</div>
                      <div className="text-[10px] opacity-75 truncate">{d.title_tr}</div>
                    </button>
                  ))}
                  {filteredDocs.length === 0 && (
                    <div className="p-2 text-[11px] opacity-60">No matching docs.</div>
                  )}
                </div>
                <div className="col-span-7 win32-sunken overflow-auto p-2 space-y-2 text-[11px]">
                  {activeDoc ? (
                    <>
                      <div>
                        <div className="font-bold text-[12px]" style={{ color: 'var(--accent)' }}>
                          {activeDoc.title_en}
                        </div>
                        <div className="text-[10px] font-semibold opacity-80">
                          {activeDoc.title_tr}
                        </div>
                        <p className="mt-1 leading-snug">{activeDoc.summary_en}</p>
                        <p className="mt-0.5 leading-snug opacity-80">{activeDoc.summary_tr}</p>
                      </div>
                      {activeDoc.snippets.length > 0 && (
                        <div className="space-y-1.5 pt-1 border-t border-black/10">
                          <div className="font-bold text-[10px] uppercase opacity-75">
                            Runnable Snippets ({activeDoc.snippets.length})
                          </div>
                          {activeDoc.snippets.map((snip, idx) => (
                            <div key={idx} className="win32-sunken p-1.5 bg-black/5">
                              <div className="flex items-center justify-between mb-1">
                                <span className="font-mono text-[10px] opacity-70">
                                  {snip.title || `Snippet #${idx + 1}`}
                                </span>
                                {onLoadCode && (
                                  <button
                                    type="button"
                                    onClick={() => {
                                      onLoadCode(snip.code, `${activeDoc.id}.asm`);
                                      onClose();
                                    }}
                                    className="win32-btn px-2 py-0.5 text-[10px] flex items-center gap-1 font-bold"
                                  >
                                    <Play className="w-2.5 h-2.5" />
                                    Try in Editor / Düzenleyicide Dene
                                  </button>
                                )}
                              </div>
                              <pre className="font-mono text-[10px] whitespace-pre-wrap overflow-x-auto max-h-40">
                                {snip.code}
                              </pre>
                            </div>
                          ))}
                        </div>
                      )}
                    </>
                  ) : (
                    <div className="opacity-60">Select a document to view details.</div>
                  )}
                </div>
              </div>
            </div>
          )}

          {tab === 'inst' && (
            <div className="space-y-1 font-mono text-[11px]">
              {INSTRUCTION_DOCS.filter(
                (d) =>
                  !q ||
                  d.mnemonic.toLowerCase().includes(q) ||
                  d.category.toLowerCase().includes(q) ||
                  d.summary.toLowerCase().includes(q),
              ).map((d) => (
                <div key={d.mnemonic} className="p-1.5 border-b border-black/10">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-bold" style={{ color: 'var(--accent)' }}>
                      {d.syntax}
                    </span>
                    <span className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                      {d.category} | flags: {d.flags}
                    </span>
                  </div>
                  <div className="mt-0.5">{d.summary}</div>
                </div>
              ))}
            </div>
          )}

          {tab === 'int' && (
            <div className="space-y-1 font-mono text-[11px]">
              {INTERRUPT_DOCS.filter(
                (d) =>
                  !q ||
                  d.interrupt.toLowerCase().includes(q) ||
                  d.ah.toLowerCase().includes(q) ||
                  d.title.toLowerCase().includes(q) ||
                  d.inputs.toLowerCase().includes(q) ||
                  d.outputs.toLowerCase().includes(q),
              ).map((d, idx) => (
                <div key={idx} className="p-1.5 border-b border-black/10">
                  <div className="font-bold" style={{ color: 'var(--accent)' }}>
                    {d.interrupt} / AH={d.ah} — {d.title}
                  </div>
                  <div className="mt-0.5">
                    <strong>In:</strong> {d.inputs} | <strong>Out:</strong> {d.outputs}
                  </div>
                </div>
              ))}
            </div>
          )}

          {tab === 'dev' && (
            <div className="space-y-1 font-mono text-[11px]">
              {VIRTUAL_DEVICE_PORTS.filter(
                (d) =>
                  !q ||
                  d.name.toLowerCase().includes(q) ||
                  d.directive.toLowerCase().includes(q) ||
                  d.ports.toLowerCase().includes(q) ||
                  d.desc.toLowerCase().includes(q),
              ).map((d) => (
                <div key={d.id} className="p-1.5 border-b border-black/10">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-bold" style={{ color: 'var(--accent)' }}>
                      {d.name} <span className="opacity-75 font-normal">({d.directive})</span>
                    </span>
                    <span className="font-bold">Port {d.ports}</span>
                  </div>
                  <div className="mt-0.5">{d.desc}</div>
                </div>
              ))}
            </div>
          )}

          {tab === 'keys' && (
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 font-mono text-[11px]">
              {[
                ['F5', 'Compile & Emulate'],
                ['F7', 'Compile only'],
                ['F4', 'Reload program in Emulator'],
                ['F8', 'Single Step'],
                ['Shift+F8 / F10', 'Step Over (CALL / INT)'],
                ['F6', 'Step Back'],
                ['F9', 'Run / Pause'],
                ['Ctrl+S', 'Save .asm file'],
                ['Ctrl+F2', 'Toggle line bookmark'],
                ['F1', 'Documentation & Reference'],
                ['Esc', 'Close active dialog / menu'],
              ].map(([k, desc]) => (
                <div
                  key={k}
                  className="flex items-center justify-between p-1.5 border"
                  style={{ borderColor: 'var(--border-main)' }}
                >
                  <span className="font-bold" style={{ color: 'var(--accent)' }}>
                    {k}
                  </span>
                  <span>{desc}</span>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </ModalShell>
  );
};

// ============================================================================
// 8. Lexical Flag Analyzer Modal (frmFlagAnalyzer)
// ============================================================================

export const FlagAnalyzerModal: React.FC<{
  flags: number;
  onClose: () => void;
}> = ({ flags, onClose }) => {
  const cf = (flags & FLAG_MASKS.CF) !== 0;
  const zf = (flags & FLAG_MASKS.ZF) !== 0;
  const sf = (flags & FLAG_MASKS.SF) !== 0;
  const of = (flags & FLAG_MASKS.OF) !== 0;
  const pf = (flags & FLAG_MASKS.PF) !== 0;

  const branches = [
    { mnem: 'JE / JZ', cond: 'ZF = 1', willJump: zf, desc: 'Jump if equal / zero' },
    { mnem: 'JNE / JNZ', cond: 'ZF = 0', willJump: !zf, desc: 'Jump if not equal / not zero' },
    { mnem: 'JB / JC / JNAE', cond: 'CF = 1', willJump: cf, desc: 'Unsigned below / carry' },
    { mnem: 'JAE / JNC / JNB', cond: 'CF = 0', willJump: !cf, desc: 'Unsigned above or equal' },
    { mnem: 'JA / JNBE', cond: 'CF = 0 & ZF = 0', willJump: !cf && !zf, desc: 'Unsigned above' },
    { mnem: 'JBE / JNA', cond: 'CF = 1 | ZF = 1', willJump: cf || zf, desc: 'Unsigned below or equal' },
    { mnem: 'JL / JNGE', cond: 'SF != OF', willJump: sf !== of, desc: 'Signed less' },
    { mnem: 'JGE / JNL', cond: 'SF = OF', willJump: sf === of, desc: 'Signed greater or equal' },
    { mnem: 'JG / JNLE', cond: 'ZF = 0 & SF = OF', willJump: !zf && sf === of, desc: 'Signed greater' },
    { mnem: 'JLE / JNG', cond: 'ZF = 1 | SF != OF', willJump: zf || sf !== of, desc: 'Signed less or equal' },
    { mnem: 'JS / JNS', cond: 'SF = 1 / 0', willJump: sf, desc: 'Sign flag set (negative)' },
    { mnem: 'JO / JNO', cond: 'OF = 1 / 0', willJump: of, desc: 'Signed overflow' },
    { mnem: 'JP / JPE', cond: 'PF = 1', willJump: pf, desc: 'Parity even' },
  ];

  return (
    <ModalShell
      title="lexical flag analyser"
      icon={<Sliders className="w-3.5 h-3.5 text-white" />}
      onClose={onClose}
    >
      <div className="p-2.5 space-y-2 text-[11px] font-mono">
        <div className="flex items-center justify-between">
          <span>
            FLAGS = <strong>{hex4(flags)}h</strong> (CF={cf ? 1 : 0} ZF={zf ? 1 : 0} SF={sf ? 1 : 0} OF={of ? 1 : 0} PF={pf ? 1 : 0})
          </span>
        </div>
        <div className="win32-sunken max-h-72 overflow-auto p-1" style={{ backgroundColor: 'var(--bg-surface)' }}>
          <table className="w-full text-left border-collapse">
            <thead>
              <tr style={{ backgroundColor: 'var(--bg-face)' }}>
                <th className="py-0.5 px-1.5">Instruction</th>
                <th className="py-0.5 px-1.5">Condition</th>
                <th className="py-0.5 px-1.5">Result</th>
                <th className="py-0.5 px-1.5">Meaning</th>
              </tr>
            </thead>
            <tbody>
              {branches.map((b) => (
                <tr key={b.mnem} className="border-b border-black/10">
                  <td className="py-0.5 px-1.5 font-bold">{b.mnem}</td>
                  <td className="py-0.5 px-1.5">{b.cond}</td>
                  <td
                    className="py-0.5 px-1.5 font-bold"
                    style={{ color: b.willJump ? '#008000' : '#808080' }}
                  >
                    {b.willJump ? 'JUMP' : 'no jump'}
                  </td>
                  <td className="py-0.5 px-1.5">{b.desc}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="flex justify-end">
          <button type="button" onClick={onClose} className="win32-btn px-4 py-1 text-[11px]">
            Close
          </button>
        </div>
      </div>
    </ModalShell>
  );
};

// ============================================================================
// 9. About Modal (frmAbout)
// ============================================================================

export const AboutModal: React.FC<{
  rustHealth: RustHealthStatus;
  onClose: () => void;
}> = ({ rustHealth, onClose }) => (
  <ModalShell
    title="about RetroProc"
    icon={<Info className="w-3.5 h-3.5 text-white" />}
    onClose={onClose}
  >
    <div className="p-4 space-y-3 text-[11px]">
      <div className="flex items-start gap-3">
        <div className="win32-raised p-2.5 shrink-0 flex items-center justify-center bg-[#0a246a] text-white">
          <Cpu className="w-8 h-8" />
        </div>
        <div className="space-y-1">
          <div className="text-[14px] font-bold">RetroProc - assembler & microprocessor emulator</div>
          <div className="font-mono text-[11px]" style={{ color: 'var(--accent)' }}>
            Win95-style IDE · emu8086 v4.08 bit-for-bit compatible · Native Rust / Web engines
          </div>
          <p className="m-0 leading-relaxed" style={{ color: 'var(--text-muted)' }}>
            Full 8086/8088 assembler (.COM / .EXE / .BIN / .BOOT), cycle-accurate CPU core with step-back history,
            CGA 80x25 text & VGA Mode 13h 320x200 display, BIOS/DOS interrupts, and all 8 virtual hardware devices.
          </p>
        </div>
      </div>

      <div className="win32-sunken p-2 font-mono text-[11px]" style={{ backgroundColor: 'var(--bg-surface)' }}>
        <div>Backend Engine: {rustHealth.online ? `${rustHealth.engine} (v${rustHealth.version ?? '4.08'})` : 'Embedded 8086 JS Engine (Rust API offline)'}</div>
        <div>UI Spec Parity: frmMain, frmEmulation (3-column), frmScreen, frmFLAGS, frmVars, frmStack, frmMemory, frmDebugLog</div>
      </div>

      <div className="flex justify-end">
        <button type="button" onClick={onClose} className="win32-btn px-5 py-1 text-[11px] font-bold">
          OK
        </button>
      </div>
    </div>
  </ModalShell>
);
