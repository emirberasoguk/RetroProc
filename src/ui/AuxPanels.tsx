import React, { useMemo, useRef, useState } from 'react';
import { Cpu8086, executeDebugCommand } from '../core/cpu';
import { cp437ToChar } from '../core/palettes';
import { hex2, hex4, type AssemblerResult, type SymbolEntry } from '../core/types';

export type AuxTab = 'memory' | 'vars' | 'stack' | 'cli' | 'stop' | 'listing';

export interface AuxPanelsProps {
  cpu: Cpu8086;
  program: AssemblerResult | null;
  version: number;
  onCpuMutate: () => void;
  onDownloadBinary: () => void;
  activeTab?: AuxTab;
  onTabChange?: (tab: AuxTab) => void;
  onClose?: () => void;
  theme?: 'studio' | 'classic';
}

type VarFormat = 'hex' | 'signed' | 'unsigned' | 'bin' | 'ascii';

function parseHex16(s: string, fallback: number): number {
  const cleaned = s.trim().replace(/^0x/i, '').replace(/h$/i, '');
  const v = parseInt(cleaned, 16);
  return Number.isNaN(v) ? fallback : v & 0xffff;
}

function formatVarValue(
  cpu: Cpu8086,
  sym: SymbolEntry,
  elements: number,
  format: VarFormat,
): string {
  const vals: string[] = [];
  const step = sym.size === 2 ? 2 : sym.size === 4 ? 4 : 1;
  for (let i = 0; i < elements; i++) {
    const off = (sym.offset + i * step) & 0xffff;
    if (sym.size === 1) {
      const b = cpu.readByte(sym.segment, off);
      if (format === 'hex') vals.push(`${hex2(b)}h`);
      else if (format === 'unsigned') vals.push(String(b));
      else if (format === 'signed') vals.push(String(b > 127 ? b - 256 : b));
      else if (format === 'bin') vals.push(b.toString(2).padStart(8, '0') + 'b');
      else vals.push(b >= 32 && b < 127 ? String.fromCharCode(b) : '.');
    } else if (sym.size === 2) {
      const w = cpu.readWord(sym.segment, off);
      if (format === 'hex') vals.push(`${hex4(w)}h`);
      else if (format === 'unsigned') vals.push(String(w));
      else if (format === 'signed') vals.push(String(w > 0x7fff ? w - 0x10000 : w));
      else if (format === 'bin') vals.push(w.toString(2).padStart(16, '0') + 'b');
      else {
        const lo = w & 0xff;
        const hi = (w >> 8) & 0xff;
        vals.push(
          (lo >= 32 && lo < 127 ? String.fromCharCode(lo) : '.') +
            (hi >= 32 && hi < 127 ? String.fromCharCode(hi) : '.'),
        );
      }
    } else {
      const lo = cpu.readWord(sym.segment, off);
      const hi = cpu.readWord(sym.segment, (off + 2) & 0xffff);
      const dw = ((hi << 16) | lo) >>> 0;
      if (format === 'hex') vals.push(`${hex4(hi)}${hex4(lo)}h`);
      else if (format === 'unsigned') vals.push(String(dw));
      else if (format === 'signed') vals.push(String(dw | 0));
      else vals.push(`${hex4(hi)}:${hex4(lo)}`);
    }
  }
  return format === 'ascii' && sym.size === 1 ? `"${vals.join('')}"` : vals.join(', ');
}

function parseSingleScalar(raw: string, size: 1 | 2 | 4): number | null {
  const s = raw.trim();
  if (!s) return null;
  if (s.startsWith("'") && s.endsWith("'") && s.length >= 3) {
    return s.charCodeAt(1) & 0xff;
  }
  let val: number;
  if (/^-?0x[0-9a-f]+$/i.test(s)) {
    val = parseInt(s, 16);
  } else if (/^-?[0-9a-f]+h$/i.test(s)) {
    const neg = s.startsWith('-');
    val = (neg ? -1 : 1) * parseInt(s.replace(/^-/, '').slice(0, -1), 16);
  } else if (/^[01]+b$/i.test(s)) {
    val = parseInt(s.slice(0, -1), 2);
  } else if (/^-?\d+$/.test(s)) {
    val = parseInt(s, 10);
  } else {
    return null;
  }
  if (Number.isNaN(val)) return null;
  if (size === 1) return val & 0xff;
  if (size === 2) return val & 0xffff;
  return val >>> 0;
}

const TAB_TITLES: Record<AuxTab, string> = {
  memory: 'Random Access Memory (aux)',
  vars: 'variables',
  stack: 'stack',
  cli: 'debug log - debug.exe emulation',
  stop: 'stop on condition',
  listing: 'symbol table & listing',
};

export const AuxPanels: React.FC<AuxPanelsProps> = ({
  cpu,
  program,
  version,
  onCpuMutate,
  onDownloadBinary,
  activeTab,
  onTabChange,
  onClose,
  theme = 'classic',
}) => {
  const isClassic = theme === 'classic';
  const [internalTab, setInternalTab] = useState<AuxTab>('memory');
  const tab = activeTab ?? internalTab;
  const setTab = (next: AuxTab) => {
    setInternalTab(next);
    onTabChange?.(next);
  };

  // Memory Editor state
  const [memSeg, setMemSeg] = useState(cpu.regs.ds);
  const [memOff, setMemOff] = useState(0);
  const [segInput, setSegInput] = useState(hex4(cpu.regs.ds));
  const [offInput, setOffInput] = useState('0000');
  const [editingByte, setEditingByte] = useState<{ rowOff: number; draft: string } | null>(null);

  // Variables state
  const [varFormat, setVarFormat] = useState<VarFormat>('hex');
  const [varElems, setVarElems] = useState<Record<string, number>>({});
  const [showConstants, setShowConstants] = useState(false);
  const [editingVar, setEditingVar] = useState<{ name: string; draft: string } | null>(null);

  // Debug CLI state
  const [cliInput, setCliInput] = useState('');
  const [cliHistory, setCliHistory] = useState<string[]>([]);
  const [cliHistoryIdx, setCliHistoryIdx] = useState(-1);
  const [cliLog, setCliLog] = useState<Array<{ cmd?: string; out: string }>>([
    { out: 'emu8086 debug.exe console ready. Type "help" for commands (d, r, rf, t, p, c, i, iw, o, ow, u).' },
  ]);
  const cliBottomRef = useRef<HTMLDivElement>(null);

  // Stop Condition state
  const [stopEnabled, setStopEnabled] = useState(cpu.stopCondition.enabled);
  const [stopExpr, setStopExpr] = useState(cpu.stopCondition.expression);

  // Listing subtab
  const [listSubTab, setListSubTab] = useState<'list' | 'symbol'>('list');

  const jumpMemory = (seg: number, off: number) => {
    const s = seg & 0xffff;
    const o = off & 0xffff;
    setMemSeg(s);
    setMemOff(o);
    setSegInput(hex4(s));
    setOffInput(hex4(o));
    setEditingByte(null);
  };

  const varSymbols = useMemo(() => {
    if (!program) return [];
    return program.symbols.filter((s) =>
      showConstants ? s.kind === 'var' || s.kind === 'equ' : s.kind === 'var',
    );
  }, [program, showConstants]);

  const runCliCommand = (rawCmd: string) => {
    const cmd = rawCmd.trim();
    if (!cmd) return;
    if (cmd.toLowerCase() === 'cls' || cmd.toLowerCase() === 'clear') {
      setCliLog([]);
      return;
    }
    const output = executeDebugCommand(cpu, cmd);
    setCliLog((prev) => [...prev.slice(-120), { cmd, out: output }]);
    setCliHistory((prev) => [cmd, ...prev.slice(0, 49)]);
    setCliHistoryIdx(-1);
    onCpuMutate();
    requestAnimationFrame(() => cliBottomRef.current?.scrollIntoView({ behavior: 'smooth' }));
  };

  const updateStopCondition = (enabled: boolean, expression: string) => {
    setStopEnabled(enabled);
    setStopExpr(expression);
    cpu.stopCondition = { enabled, expression };
    onCpuMutate();
  };

  // Stack words around SS:SP
  const stackRows = useMemo(() => {
    void version;
    const rows: Array<{ off: number; val: number; isSp: boolean; isBp: boolean }> = [];
    const sp = cpu.regs.sp & 0xffff;
    const bp = cpu.regs.bp & 0xffff;
    const ss = cpu.regs.ss & 0xffff;
    for (let delta = -4; delta <= 20; delta += 2) {
      const off = (sp + delta) & 0xffff;
      rows.push({
        off,
        val: cpu.readWord(ss, off),
        isSp: off === sp,
        isBp: off === bp,
      });
    }
    return rows;
  }, [cpu, cpu.regs.ss, cpu.regs.sp, cpu.regs.bp, version]);

  return (
    <div
      className="win32-raised flex flex-col h-full overflow-hidden"
      style={{ backgroundColor: 'var(--bg-panel)', color: 'var(--text-main)' }}
    >
      {/* Classic Win32 Sub-Window Titlebar */}
      <div className="win32-titlebar flex items-center justify-between px-1.5 py-[3px] shrink-0">
        <span className="truncate">{TAB_TITLES[tab]}</span>
        {onClose && (
          <button
            type="button"
            onClick={onClose}
            className="win32-winbtn"
            title="Hide inspector panel"
          >
            ×
          </button>
        )}
      </div>

      {/* Classic Win32 Tab Strip */}
      <div
        className="flex items-center gap-0.5 px-1 pt-1 border-b overflow-x-auto select-none shrink-0"
        style={{
          backgroundColor: 'var(--bg-face)',
          borderColor: 'var(--border-main)',
        }}
      >
        {([
          { id: 'memory', label: 'aux (mem)' },
          { id: 'vars', label: 'vars' },
          { id: 'stack', label: 'stack' },
          { id: 'cli', label: 'debug' },
          { id: 'stop', label: 'stop cond' },
          { id: 'listing', label: 'list / sym' },
        ] as const).map(({ id, label }) => {
          const active = tab === id;
          return (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={`px-2 py-0.5 text-[10.5px] whitespace-nowrap cursor-pointer ${
                active
                  ? 'win32-raised font-bold -mb-[1px] pb-[3px]'
                  : 'win32-raised-thin opacity-85 hover:opacity-100'
              }`}
              style={{
                backgroundColor: active ? 'var(--bg-panel)' : 'var(--bg-face)',
                color: active && isClassic ? '#0a246a' : 'var(--text-main)',
              }}
            >
              {label}
              {id === 'stop' && stopEnabled ? ' *' : ''}
            </button>
          );
        })}
      </div>

      {/* Tab Body */}
      <div className="flex-1 min-h-0 flex flex-col overflow-hidden p-1">
        {/* 1. MEMORY HEX EDITOR */}
        {tab === 'memory' && (
          <div className="flex-1 min-h-0 flex flex-col gap-1">
            <div className="flex flex-wrap items-center gap-1.5 text-[11px] font-mono shrink-0">
              <form
                className="flex items-center gap-1"
                onSubmit={(e) => {
                  e.preventDefault();
                  jumpMemory(parseHex16(segInput, memSeg), parseHex16(offInput, memOff));
                }}
              >
                <span style={{ color: 'var(--text-muted)' }}>Addr:</span>
                <input
                  value={segInput}
                  onChange={(e) => setSegInput(e.target.value.toUpperCase())}
                  maxLength={4}
                  className="win32-sunken w-11 px-1 h-[20px] text-center outline-none"
                  style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
                />
                <span>:</span>
                <input
                  value={offInput}
                  onChange={(e) => setOffInput(e.target.value.toUpperCase())}
                  maxLength={4}
                  className="win32-sunken w-11 px-1 h-[20px] text-center outline-none"
                  style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
                />
                <button type="submit" className="win32-btn px-2 h-[20px] text-[10px]">
                  update
                </button>
              </form>

              <div className="flex items-center gap-0.5 flex-wrap">
                {[
                  { label: 'CS:IP', seg: cpu.regs.cs, off: cpu.regs.ip },
                  { label: 'DS:0', seg: cpu.regs.ds, off: 0 },
                  { label: 'SS:SP', seg: cpu.regs.ss, off: cpu.regs.sp },
                  { label: 'B800', seg: 0xb800, off: 0 },
                  { label: 'A000', seg: 0xa000, off: 0 },
                  { label: 'IVT', seg: 0x0000, off: 0 },
                ].map((q) => (
                  <button
                    key={q.label}
                    type="button"
                    onClick={() => jumpMemory(q.seg, q.off)}
                    className="win32-btn px-1.5 h-[20px] text-[10px]"
                  >
                    {q.label}
                  </button>
                ))}
              </div>

              <div className="ml-auto flex items-center gap-0.5">
                <button
                  type="button"
                  onClick={() => jumpMemory(memSeg, (memOff - 256) & 0xffff)}
                  className="win32-btn px-1.5 h-[20px] text-[10px]"
                >
                  -256
                </button>
                <button
                  type="button"
                  onClick={() => jumpMemory(memSeg, (memOff + 256) & 0xffff)}
                  className="win32-btn px-1.5 h-[20px] text-[10px]"
                >
                  +256
                </button>
              </div>
            </div>

            <div
              className="win32-sunken flex-1 overflow-auto p-1 font-mono text-[11px] leading-[17px]"
              style={{ backgroundColor: 'var(--bg-surface)' }}
            >
              {Array.from({ length: 16 }, (_, r) => {
                const rowBase = (memOff + r * 16) & 0xffff;
                const bytes = Array.from({ length: 16 }, (__, c) =>
                  cpu.readByte(memSeg, (rowBase + c) & 0xffff),
                );
                return (
                  <div
                    key={r}
                    className={`flex items-center gap-2 whitespace-nowrap px-1 ${
                      isClassic ? 'hover:bg-[#e8f0fe]' : 'hover:bg-white/[0.04]'
                    }`}
                  >
                    <span
                      className="shrink-0 font-semibold"
                      style={{ color: isClassic ? '#000080' : '#7dd3fc' }}
                    >
                      {hex4(memSeg)}:{hex4(rowBase)}
                    </span>

                    <div className="flex items-center gap-1">
                      {bytes.map((b, c) => {
                        const cellOff = (rowBase + c) & 0xffff;
                        const isEdit = editingByte?.rowOff === cellOff;
                        return (
                          <React.Fragment key={c}>
                            {c === 8 && <span className="w-1" />}
                            {isEdit ? (
                              <input
                                autoFocus
                                maxLength={2}
                                value={editingByte.draft}
                                onChange={(e) =>
                                  setEditingByte({
                                    rowOff: cellOff,
                                    draft: e.target.value.replace(/[^0-9a-fA-F]/g, '').toUpperCase(),
                                  })
                                }
                                onBlur={() => {
                                  const v = parseInt(editingByte.draft, 16);
                                  if (!Number.isNaN(v)) {
                                    cpu.writeByte(memSeg, cellOff, v & 0xff);
                                    onCpuMutate();
                                  }
                                  setEditingByte(null);
                                }}
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter') e.currentTarget.blur();
                                  if (e.key === 'Escape') setEditingByte(null);
                                }}
                                className="w-5 text-center bg-[#0a246a] text-white outline-none"
                              />
                            ) : (
                              <button
                                type="button"
                                onClick={() => setEditingByte({ rowOff: cellOff, draft: hex2(b) })}
                                title={`Click to edit ${hex4(memSeg)}:${hex4(cellOff)}`}
                                className="w-4 text-center cursor-pointer border-0 bg-transparent p-0"
                                style={{
                                  color:
                                    b === 0
                                      ? isClassic
                                        ? '#999999'
                                        : '#64748b'
                                      : 'var(--text-main)',
                                  fontWeight: b !== 0 && isClassic ? 600 : 400,
                                }}
                              >
                                {hex2(b)}
                              </button>
                            )}
                          </React.Fragment>
                        );
                      })}
                    </div>

                    <span
                      className="pl-2 border-l select-text"
                      style={{
                        borderColor: 'var(--border-main)',
                        color: isClassic ? '#006000' : '#34d399',
                      }}
                    >
                      {bytes.map((b) => (b < 32 ? '.' : cp437ToChar(b))).join('')}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* 2. VARIABLES INSPECTOR */}
        {tab === 'vars' && (
          <div className="flex-1 min-h-0 flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2 text-[10.5px] shrink-0">
              <div className="flex items-center gap-1">
                <span style={{ color: 'var(--text-muted)' }}>show as:</span>
                {(['hex', 'signed', 'unsigned', 'bin', 'ascii'] as const).map((fmt) => (
                  <button
                    key={fmt}
                    type="button"
                    onClick={() => setVarFormat(fmt)}
                    className={`win32-btn px-1.5 py-0.5 font-mono text-[10px] ${
                      varFormat === fmt ? 'win32-btn-active font-bold' : ''
                    }`}
                  >
                    {fmt}
                  </button>
                ))}
              </div>
              <label className="inline-flex items-center gap-1 cursor-pointer">
                <input
                  type="checkbox"
                  checked={showConstants}
                  onChange={(e) => setShowConstants(e.target.checked)}
                />
                <span>EQU</span>
              </label>
            </div>

            <div className="win32-sunken flex-1 overflow-auto p-1" style={{ backgroundColor: 'var(--bg-surface)' }}>
              {varSymbols.length === 0 ? (
                <div className="text-[11px] font-mono p-3 text-center" style={{ color: 'var(--text-muted)' }}>
                  No variables defined in current program.
                </div>
              ) : (
                <table className="w-full text-left border-collapse font-mono text-[11px]">
                  <thead>
                    <tr
                      className="border-b"
                      style={{
                        borderColor: 'var(--border-main)',
                        backgroundColor: 'var(--bg-face)',
                        color: 'var(--text-main)',
                      }}
                    >
                      <th className="py-0.5 px-1.5">name</th>
                      <th className="py-0.5 px-1.5">address</th>
                      <th className="py-0.5 px-1.5">size</th>
                      <th className="py-0.5 px-1.5">elems</th>
                      <th className="py-0.5 px-1.5">value</th>
                    </tr>
                  </thead>
                  <tbody>
                    {varSymbols.map((sym) => {
                      const count = varElems[sym.name] ?? Math.min(8, Math.max(1, sym.elements || 1));
                      const valStr =
                        sym.kind === 'equ'
                          ? `${hex4(sym.value ?? 0)}h (${sym.value ?? 0})`
                          : formatVarValue(cpu, sym, count, varFormat);
                      const isEditing = editingVar?.name === sym.name;

                      return (
                        <tr
                          key={`${sym.name}-${sym.line}`}
                          className="border-b"
                          style={{ borderColor: isClassic ? '#e5e5e5' : 'rgba(255,255,255,0.06)' }}
                        >
                          <td
                            className="py-0.5 px-1.5 font-bold"
                            style={{ color: isClassic ? '#800000' : '#fcd34d' }}
                          >
                            {sym.name}
                          </td>
                          <td className="py-0.5 px-1.5" style={{ color: isClassic ? '#000080' : '#7dd3fc' }}>
                            {sym.kind === 'equ' ? 'CONST' : `${hex4(sym.segment)}:${hex4(sym.offset)}`}
                          </td>
                          <td className="py-0.5 px-1.5" style={{ color: 'var(--text-muted)' }}>
                            {sym.kind === 'equ'
                              ? 'EQU'
                              : sym.size === 1
                              ? 'byte'
                              : sym.size === 2
                              ? 'word'
                              : 'dword'}
                          </td>
                          <td className="py-0.5 px-1.5">
                            {sym.kind === 'var' && (
                              <input
                                type="number"
                                min={1}
                                max={32}
                                value={count}
                                onChange={(e) => {
                                  const n = Math.max(1, Math.min(32, parseInt(e.target.value, 10) || 1));
                                  setVarElems((prev) => ({ ...prev, [sym.name]: n }));
                                }}
                                className="win32-sunken w-10 px-1 text-center"
                                style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
                              />
                            )}
                          </td>
                          <td className="py-0.5 px-1.5">
                            {sym.kind === 'equ' ? (
                              <span>{valStr}</span>
                            ) : isEditing ? (
                              <input
                                autoFocus
                                value={editingVar.draft}
                                onChange={(e) => setEditingVar({ name: sym.name, draft: e.target.value })}
                                onBlur={() => {
                                  const parts = editingVar.draft.split(',');
                                  parts.forEach((p, idx) => {
                                    const parsed = parseSingleScalar(p, (sym.size > 4 ? 4 : sym.size) as 1 | 2 | 4);
                                    if (parsed === null) return;
                                    const off = (sym.offset + idx * sym.size) & 0xffff;
                                    if (sym.size === 1) cpu.writeByte(sym.segment, off, parsed);
                                    else if (sym.size === 2) cpu.writeWord(sym.segment, off, parsed);
                                    else {
                                      cpu.writeWord(sym.segment, off, parsed & 0xffff);
                                      cpu.writeWord(sym.segment, (off + 2) & 0xffff, (parsed >>> 16) & 0xffff);
                                    }
                                  });
                                  setEditingVar(null);
                                  onCpuMutate();
                                }}
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter') e.currentTarget.blur();
                                  if (e.key === 'Escape') setEditingVar(null);
                                }}
                                className="w-full px-1 bg-[#0a246a] text-white outline-none"
                              />
                            ) : (
                              <button
                                type="button"
                                onClick={() => setEditingVar({ name: sym.name, draft: valStr })}
                                className="text-left border-0 bg-transparent p-0 hover:underline cursor-pointer font-mono"
                                style={{ color: isClassic ? '#0000ff' : '#34d399' }}
                              >
                                {valStr}
                              </button>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              )}
            </div>
          </div>
        )}

        {/* 3. STACK VIEWER */}
        {tab === 'stack' && (
          <div className="win32-sunken flex-1 overflow-auto p-1 font-mono text-[11px]" style={{ backgroundColor: 'var(--bg-surface)' }}>
            <table className="w-full text-left border-collapse">
              <thead>
                <tr
                  className="border-b"
                  style={{
                    borderColor: 'var(--border-main)',
                    backgroundColor: 'var(--bg-face)',
                  }}
                >
                  <th className="py-0.5 px-1.5">SS:offset</th>
                  <th className="py-0.5 px-1.5">word (hex)</th>
                  <th className="py-0.5 px-1.5">dec (signed)</th>
                  <th className="py-0.5 px-1.5">ptr</th>
                </tr>
              </thead>
              <tbody>
                {stackRows.map((row) => {
                  const s = row.val > 0x7fff ? row.val - 0x10000 : row.val;
                  return (
                    <tr
                      key={row.off}
                      style={{
                        backgroundColor: row.isSp
                          ? isClassic
                            ? '#ffff00'
                            : 'rgba(250, 204, 21, 0.25)'
                          : undefined,
                        color: row.isSp && isClassic ? '#000000' : 'var(--text-main)',
                      }}
                      className={`border-b ${row.isSp ? 'font-bold' : ''}`}
                    >
                      <td className="py-0.5 px-1.5" style={{ color: row.isSp && isClassic ? '#000000' : isClassic ? '#000080' : '#7dd3fc' }}>
                        {hex4(cpu.regs.ss)}:{hex4(row.off)}
                      </td>
                      <td className="py-0.5 px-1.5 font-semibold">{hex4(row.val)}h</td>
                      <td className="py-0.5 px-1.5" style={{ color: row.isSp && isClassic ? '#000000' : 'var(--text-muted)' }}>
                        {row.val} ({s})
                      </td>
                      <td className="py-0.5 px-1.5">
                        {row.isSp && <span className="font-bold mr-1">← SP</span>}
                        {row.isBp && <span className="font-bold">← BP</span>}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}

        {/* 4. DEBUG CLI (debug.exe emulation) */}
        {tab === 'cli' && (
          <div className="flex-1 min-h-0 flex flex-col gap-1">
            <div className="flex items-center gap-1 text-[10px] font-mono shrink-0">
              <span style={{ color: 'var(--text-muted)' }}>cmd:</span>
              {['r', 'd ds:0', 'u cs:ip', 't', 'help'].map((qc) => (
                <button
                  key={qc}
                  type="button"
                  onClick={() => runCliCommand(qc)}
                  className="win32-btn px-1.5 py-0.5 text-[10px]"
                >
                  {qc}
                </button>
              ))}
              <button
                type="button"
                onClick={() => setCliLog([])}
                className="win32-btn ml-auto px-1.5 py-0.5 text-[10px]"
              >
                clear
              </button>
            </div>

            <div
              className="win32-sunken flex-1 overflow-auto p-1.5 font-mono text-[11px] space-y-1.5"
              style={{
                backgroundColor: isClassic ? '#ffffff' : 'var(--bg-surface)',
                color: 'var(--text-main)',
              }}
            >
              {cliLog.map((entry, idx) => (
                <div key={idx} className="space-y-0.5">
                  {entry.cmd && (
                    <div style={{ color: isClassic ? '#0000ff' : '#38bdf8' }} className="font-bold">
                      - {entry.cmd}
                    </div>
                  )}
                  <pre className="m-0 whitespace-pre-wrap">{entry.out}</pre>
                </div>
              ))}
              <div ref={cliBottomRef} />
            </div>

            <form
              onSubmit={(e) => {
                e.preventDefault();
                runCliCommand(cliInput);
                setCliInput('');
              }}
              className="flex items-center gap-1 font-mono text-[11px] shrink-0"
            >
              <span className="font-bold">-</span>
              <input
                type="text"
                value={cliInput}
                onChange={(e) => setCliInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowUp' && cliHistory.length > 0) {
                    e.preventDefault();
                    const nextIdx = Math.min(cliHistory.length - 1, cliHistoryIdx + 1);
                    setCliHistoryIdx(nextIdx);
                    setCliInput(cliHistory[nextIdx]);
                  } else if (e.key === 'ArrowDown') {
                    e.preventDefault();
                    const nextIdx = cliHistoryIdx - 1;
                    if (nextIdx < 0) {
                      setCliHistoryIdx(-1);
                      setCliInput('');
                    } else {
                      setCliHistoryIdx(nextIdx);
                      setCliInput(cliHistory[nextIdx]);
                    }
                  }
                }}
                placeholder="d, r, rf, t, p, c, i, iw, o, ow, u, help"
                className="win32-sunken flex-1 px-1.5 h-[22px] outline-none"
                style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
              />
              <button type="submit" className="win32-btn px-2 h-[22px] text-[10px]">
                run
              </button>
            </form>
          </div>
        )}

        {/* 5. STOP ON CONDITION */}
        {tab === 'stop' && (
          <div className="win32-sunken flex-1 overflow-auto p-2.5 space-y-2.5 text-[11px]" style={{ backgroundColor: 'var(--bg-surface)' }}>
            <label className="flex items-center gap-2 font-bold cursor-pointer">
              <input
                type="checkbox"
                checked={stopEnabled}
                onChange={(e) => updateStopCondition(e.target.checked, stopExpr)}
              />
              <span>Enable Stop on Condition while Running</span>
            </label>

            <div className="space-y-1">
              <label className="block font-mono text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
                Condition Expression:
              </label>
              <input
                type="text"
                value={stopExpr}
                onChange={(e) => updateStopCondition(stopEnabled, e.target.value)}
                placeholder="e.g. AX == 0Ah   or   CX == 0   or   CF == 1"
                className="win32-sunken w-full px-2 py-1 font-mono text-[11px] outline-none"
                style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
              />
            </div>

            <div className="space-y-1">
              <div className="text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
                Quick Presets:
              </div>
              <div className="flex flex-wrap gap-1">
                {['AX == 0', 'AX == 0Ah', 'CX == 0', 'CF == 1', 'ZF == 1', 'IP == 0110h'].map((preset) => (
                  <button
                    key={preset}
                    type="button"
                    onClick={() => updateStopCondition(true, preset)}
                    className="win32-btn px-2 py-0.5 font-mono text-[10.5px]"
                  >
                    {preset}
                  </button>
                ))}
              </div>
            </div>

            <div className="text-[10.5px] font-mono p-1.5 border" style={{ borderColor: 'var(--border-main)', color: 'var(--text-muted)' }}>
              Registers: AX..DI, AH/AL..DH/DL, CS..ES, IP | Flags: CF, ZF, SF, OF, PF, AF, IF, DF | Ops: ==, !=, &lt;, &lt;=, &gt;, &gt;=
            </div>
          </div>
        )}

        {/* 6. LISTING & SYMBOLS */}
        {tab === 'listing' && (
          <div className="flex-1 min-h-0 flex flex-col gap-1">
            <div className="flex items-center justify-between text-[10.5px] shrink-0">
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => setListSubTab('list')}
                  className={`win32-btn px-2 py-0.5 ${listSubTab === 'list' ? 'win32-btn-active font-bold' : ''}`}
                >
                  .list
                </button>
                <button
                  type="button"
                  onClick={() => setListSubTab('symbol')}
                  className={`win32-btn px-2 py-0.5 ${listSubTab === 'symbol' ? 'win32-btn-active font-bold' : ''}`}
                >
                  .symbol
                </button>
              </div>

              {program && program.ok && (
                <button
                  type="button"
                  onClick={onDownloadBinary}
                  className="win32-btn px-2 py-0.5 text-[10px] font-bold"
                >
                  save .{program.format} ({program.binary.length}B)
                </button>
              )}
            </div>

            <pre
              className="win32-sunken flex-1 overflow-auto p-1.5 m-0 font-mono text-[11px] leading-[16px] whitespace-pre"
              style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
            >
              {!program
                ? 'Compile program to inspect listing and symbol tables.'
                : listSubTab === 'list'
                ? program.listingText || '(empty listing)'
                : program.symbolText || '(no symbols)'}
            </pre>
          </div>
        )}
      </div>
    </div>
  );
};
