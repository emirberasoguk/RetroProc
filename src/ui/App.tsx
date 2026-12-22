import React, { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import {
  Binary,
  Bug,
  Calculator,
  Check,
  Cpu,
  FileCode2,
  FilePlus2,
  Flag,
  FolderOpen,
  Hammer,
  HelpCircle,
  Info,
  Layers,
  Monitor,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  Save,
  Settings,
  SkipForward,
  Square,
  StepBack,
  StepForward,
  Terminal,
  Upload,
  Variable,
} from 'lucide-react';
import { assemble } from '../core/assembler';
import { Cpu8086 } from '../core/cpu';
import {
  hex4,
  physAddr,
  type AssemblerError,
  type AssemblerResult,
  type RegisterState,
  type VirtualDeviceId,
} from '../core/types';
import { ASM_EXAMPLES, type AsmExample } from '../data/examples';
import type { AsmTemplate } from '../data/templates';
import { DEVICE_METADATA, DeviceManager, DeviceWindow, PortBus } from '../devices';
import { AuxPanels, type AuxTab } from './AuxPanels';
import { CodeEditor } from './CodeEditor';
import { DisassemblyPanel } from './DisassemblyPanel';
import { OriginalSourcePanel } from './OriginalSourcePanel';
import { RegistersPanel } from './RegistersPanel';
import { ScreenPanel } from './ScreenPanel';
import {
  AboutModal,
  AsciiTableModal,
  BaseConverterModal,
  CalculatorModal,
  ExamplesModal,
  FlagAnalyzerModal,
  OptionsModal,
  ReferenceModal,
  TemplatesModal,
  type ActiveModalKind,
} from './ToolsModals';
import { WelcomeModal, Tutorial } from './Tour';
import { FloatingWindow, DraggablePane } from './FloatingWindow';
import {
  checkRustHealth,
  verifyAssembleWithRust,
  type RustAssembleVerification,
  type RustHealthStatus,
} from './rustBackend';

type ThemeMode = 'classic' | 'studio';
type EditorMenu = null | 'file' | 'edit' | 'view' | 'run' | 'tools' | 'help';
type EmuMenu = null | 'file' | 'math' | 'debug' | 'view' | 'external' | 'devices' | 'vdrive' | 'help';

const ALL_DEVICE_IDS: VirtualDeviceId[] = [
  'led_display',
  'traffic_lights',
  'stepper_motor',
  'thermometer',
  'robot',
  'printer',
  'simple',
  'vga_state',
];

const DEVICE_EXE_NAMES: Record<VirtualDeviceId, string> = {
  led_display: 'LED_Display.exe',
  traffic_lights: 'Traffic_Lights.exe',
  stepper_motor: 'Stepper_motor.exe',
  thermometer: 'Thermometer.exe',
  robot: 'Robot.exe',
  printer: 'Printer.exe',
  simple: 'Simple.exe',
  vga_state: 'VGA_STATE.exe',
};

function triggerDownload(filename: string, data: BlobPart, mime = 'application/octet-stream') {
  const blob = new Blob([data], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

export const App: React.FC = () => {
  // Core singletons persisted across renders
  const engineRef = useRef<{
    portBus: PortBus;
    deviceManager: DeviceManager;
    cpu: Cpu8086;
  } | null>(null);

  if (!engineRef.current) {
    const portBus = new PortBus();
    const deviceManager = new DeviceManager(portBus);
    const cpu = new Cpu8086(portBus);
    engineRef.current = { portBus, deviceManager, cpu };
  }

  const { deviceManager, cpu } = engineRef.current;

  useSyncExternalStore(
    (cb) => deviceManager.subscribe(cb),
    () => deviceManager.version,
  );

  // Default to authentic Classic Win32 emu8086 v4.08 theme & Emulator-ready workspace
  const [theme, setTheme] = useState<ThemeMode>('classic');
  const [fileName, setFileName] = useState<string>('hello_world.asm');
  const [code, setCode] = useState<string>(ASM_EXAMPLES[0].code);
  const [compileResult, setCompileResult] = useState<AssemblerResult | null>(null);
  const [loadedProgram, setLoadedProgram] = useState<AssemblerResult | null>(null);
  const [cpuVersion, setCpuVersion] = useState(0);
  const [isRunning, setIsRunning] = useState(false);
  const [stepDelayMs, setStepDelayMs] = useState(0);

  // Floating Win95 windows on the desktop (frmMain, frmEmulation and the inspectors)
  const [showScreen, setShowScreen] = useState(true);
  const [showSource, setShowSource] = useState(true);
  const [showFlags, setShowFlags] = useState(true);
  const [showAux, setShowAux] = useState(false);
  const [auxTab, setAuxTab] = useState<AuxTab>('memory');
  const [winEditor, setWinEditor] = useState(true);
  const [winEmulator, setWinEmulator] = useState(true);
  const [zorder, setZorder] = useState<string[]>(['emulator', 'editor']);
  const [floatingDevices, setFloatingDevices] = useState(true);

  const focusWin = useCallback((id: string) => {
    setZorder((z) => (z[z.length - 1] === id ? z : [...z.filter((x) => x !== id), id]));
  }, []);
  const zIndexOf = (id: string) => 20 + Math.max(0, zorder.indexOf(id));

  // Editor preferences & bookmarks
  const [showLineNumbers, setShowLineNumbers] = useState(true);
  const [editorFontSize, setEditorFontSize] = useState(13);
  const [bookmarks, setBookmarks] = useState<Set<number>>(() => new Set());

  // Menus, modals, and status
  const [statusMessage, setStatusMessage] = useState<string>(
    'Ready — Press F8 (single step), F9 (run), or F5 (compile & emulate).',
  );
  const [openEditorMenu, setOpenEditorMenu] = useState<EditorMenu>(null);
  const [openEmuMenu, setOpenEmuMenu] = useState<EmuMenu>(null);
  const [activeModal, setActiveModal] = useState<ActiveModalKind>(null);
  const [tourStep, setTourStep] = useState<number | null>(null);
  const [jumpToLine, setJumpToLine] = useState<{ line: number; nonce: number } | null>(null);

  // Show the Welcome window on the first visit.
  useEffect(() => {
    try {
      if (localStorage.getItem('retroproc.welcomed') !== '1') setActiveModal('welcome');
    } catch {
      /* ignore */
    }
  }, []);

  // Native Rust backend health & assembly parity verification
  const [rustHealth, setRustHealth] = useState<RustHealthStatus>({
    online: false,
    engine: 'Native Rust Engine',
  });
  const [rustVerify, setRustVerify] = useState<RustAssembleVerification | null>(null);

  const fileInputRef = useRef<HTMLInputElement>(null);
  const wasRunningBeforeKeyRef = useRef(false);
  const isRunningRef = useRef(isRunning);
  isRunningRef.current = isRunning;
  const stepDelayRef = useRef(stepDelayMs);
  stepDelayRef.current = stepDelayMs;

  const bumpCpu = useCallback(() => {
    setCpuVersion((v) => v + 1);
  }, []);

  const activeDevices = deviceManager.getActiveDevices();

  // Probe Native Rust backend `/api/health` on startup
  const probeRustBackend = useCallback(() => {
    checkRustHealth().then((status) => {
      setRustHealth(status);
    });
  }, []);

  useEffect(() => {
    probeRustBackend();
  }, [probeRustBackend]);

  // Pre-load default example into CPU on initial mount so Emulator view is immediately ready
  const didInitRef = useRef(false);
  useEffect(() => {
    if (didInitRef.current) return;
    didInitRef.current = true;
    const initial = assemble(ASM_EXAMPLES[0].code);
    setCompileResult(initial);
    if (initial.ok) {
      cpu.reset();
      cpu.loadProgram(initial);
      setLoadedProgram(initial);
      bumpCpu();
    }
  }, [cpu, bumpCpu]);

  // Helper to asynchronously verify assembly with Native Rust `/api/assemble`
  const runRustAssembleCheck = useCallback(
    (src: string, jsRes: AssemblerResult) => {
      if (!rustHealth.online) return;
      verifyAssembleWithRust(src, jsRes.ok ? jsRes.binary : null).then((ver) => {
        if (ver) setRustVerify(ver);
      });
    },
    [rustHealth.online],
  );

  // Compile only (F7)
  const handleCompile = useCallback((): AssemblerResult => {
    const res = assemble(code);
    setCompileResult(res);
    setRustVerify(null);
    if (res.ok) {
      setStatusMessage(
        `Compiled ${res.format.toUpperCase()} (${res.binary.length} bytes, ${res.errors.length} warnings).`,
      );
      runRustAssembleCheck(code, res);
    } else {
      const firstErr = res.errors.find((e: AssemblerError) => e.severity === 'error') ?? res.errors[0];
      setStatusMessage(
        `Compile failed (${res.errors.length} issue${res.errors.length === 1 ? '' : 's'}): Line ${firstErr?.line ?? '?'} — ${firstErr?.message ?? 'Error'}`,
      );
      if (firstErr) {
        setJumpToLine({ line: firstErr.line, nonce: Date.now() });
      }
    }
    return res;
  }, [code, runRustAssembleCheck]);

  function detectSmartDevices(source: string): VirtualDeviceId[] {
  const found = new Set<VirtualDeviceId>();
  for (const rawLine of source.split(/\r?\n/)) {
    const line = rawLine.split(';')[0]?.trim().toUpperCase();
    if (!line) continue;
    if (/\bOUT\s+199\b/.test(line)) found.add('led_display');
    if (/\bOUT\s+4\b/.test(line)) found.add('traffic_lights');
    if (/\bOUT\s+7\b/.test(line)) found.add('stepper_motor');
    if (/\bOUT\s+(9|10|11)\b/.test(line)) found.add('robot');
    if (/\b(IN\s+125|OUT\s+127)\b/.test(line)) found.add('thermometer');
    if (/\bOUT\s+130\b/.test(line)) found.add('printer');
    if (/\b(IN\s+110|OUT\s+112)\b/.test(line)) found.add('simple');
  }
  return Array.from(found);
}

// Compile + Load into CPU + Open Emulator (F5)
  const handleEmulate = useCallback(
    (overrideCode?: string, overrideName?: string) => {
      const src = overrideCode ?? code;
      const res = assemble(src);
      setCompileResult(res);
      setRustVerify(null);
      if (!res.ok) {
        const firstErr = res.errors.find((e: AssemblerError) => e.severity === 'error') ?? res.errors[0];
        setStatusMessage(
          `Cannot emulate — Line ${firstErr?.line ?? '?'}: ${firstErr?.message ?? 'Assembly error'}`,
        );
        if (firstErr) {
          setJumpToLine({ line: firstErr.line, nonce: Date.now() });
        }
        return;
      }

      setIsRunning(false);
      wasRunningBeforeKeyRef.current = false;
      cpu.reset();
      deviceManager.reset(true);
      for (const devId of res.startDevices) {
        deviceManager.activate(devId);
      }
      for (const devId of detectSmartDevices(src)) {
        deviceManager.activate(devId);
      }
      cpu.loadProgram(res);
      setLoadedProgram(res);
      setWinEmulator(true);
      focusWin('emulator');
      setShowScreen(true);
      if (overrideName) setFileName(overrideName);
      setStatusMessage(
        `Loaded ${res.format.toUpperCase()} (${res.binary.length} bytes) at ${hex4(res.initialRegisters.cs)}:${hex4(res.initialRegisters.ip)}.`,
      );
      bumpCpu();
      runRustAssembleCheck(src, res);
    },
    [code, cpu, deviceManager, focusWin, bumpCpu, runRustAssembleCheck],
  );

  const handleReload = useCallback(() => {
    handleEmulate();
  }, [handleEmulate]);

  const handleResetCpu = useCallback(() => {
    setIsRunning(false);
    wasRunningBeforeKeyRef.current = false;
    cpu.reset();
    deviceManager.reset(true);
    if (loadedProgram) {
      for (const devId of loadedProgram.startDevices) {
        deviceManager.activate(devId);
      }
      cpu.loadProgram(loadedProgram);
    }
    bumpCpu();
    setStatusMessage('Emulator & RAM reset.');
  }, [cpu, deviceManager, loadedProgram, bumpCpu]);

  // Single Step (F8)
  const handleStep = useCallback(() => {
    if (!loadedProgram) {
      handleEmulate();
      return;
    }
    setIsRunning(false);
    const sr = cpu.step();
    deviceManager.tick(30);
    bumpCpu();
    if (sr.stopConditionMatched) {
      setStatusMessage(`Stopped: condition matched (${sr.stopConditionMatched})`);
    } else if (sr.error) {
      setStatusMessage(`CPU Error: ${sr.error}`);
    } else if (sr.status === 'waiting_key') {
      setStatusMessage('Waiting for keyboard input — click original screen and type.');
    } else if (sr.status === 'halted') {
      setStatusMessage(`Program halted cleanly after ${cpu.stepCount} steps.`);
    } else if (sr.executed) {
      setStatusMessage(`Executed ${sr.executed.text}`);
    }
  }, [loadedProgram, handleEmulate, cpu, deviceManager, bumpCpu]);

  // Step Back (F6)
  const handleStepBack = useCallback(() => {
    if (!loadedProgram || !cpu.canStepBack) return;
    setIsRunning(false);
    cpu.stepBack();
    bumpCpu();
    setStatusMessage(`Stepped back to ${hex4(cpu.regs.cs)}:${hex4(cpu.regs.ip)}`);
  }, [loadedProgram, cpu, bumpCpu]);

  // Step Over (Shift+F8 / F10)
  const handleStepOver = useCallback(() => {
    if (!loadedProgram) {
      handleEmulate();
      return;
    }
    setIsRunning(false);
    const sr = cpu.stepOver();
    deviceManager.tick(30);
    bumpCpu();
    if (sr.stopConditionMatched) {
      setStatusMessage(`Stopped: condition matched (${sr.stopConditionMatched})`);
    } else if (sr.status === 'waiting_key') {
      setStatusMessage('Waiting for keyboard input — click original screen and type.');
    } else if (sr.status === 'halted') {
      setStatusMessage(`Program halted cleanly after ${cpu.stepCount} steps.`);
    }
  }, [loadedProgram, handleEmulate, cpu, deviceManager, bumpCpu]);

  // Run / Pause (F9)
  const handleToggleRun = useCallback(() => {
    if (!loadedProgram) {
      handleEmulate();
      return;
    }
    if (isRunning) {
      setIsRunning(false);
      wasRunningBeforeKeyRef.current = false;
      setStatusMessage('Paused.');
      return;
    }
    if (cpu.status === 'halted' || cpu.status === 'error') {
      cpu.reset();
      deviceManager.reset(true);
      for (const devId of loadedProgram.startDevices) {
        deviceManager.activate(devId);
      }
      cpu.loadProgram(loadedProgram);
      bumpCpu();
    }
    setIsRunning(true);
    setStatusMessage('Running...');
  }, [loadedProgram, isRunning, handleEmulate, cpu, deviceManager, bumpCpu]);

  const handleStop = useCallback(() => {
    setIsRunning(false);
    wasRunningBeforeKeyRef.current = false;
    if (cpu.status === 'waiting_key') {
      cpu.status = 'paused';
      bumpCpu();
    }
    setStatusMessage(`Stopped at ${hex4(cpu.regs.cs)}:${hex4(cpu.regs.ip)}.`);
  }, [cpu, bumpCpu]);

  const handleScreenKeySent = useCallback(() => {
    if (cpu.status === 'waiting_key') {
      const sr = cpu.step();
      bumpCpu();
      if (wasRunningBeforeKeyRef.current && sr.status !== 'halted' && sr.status !== 'error' && sr.status !== 'waiting_key') {
        wasRunningBeforeKeyRef.current = false;
        setIsRunning(true);
      }
    } else {
      bumpCpu();
    }
  }, [cpu, bumpCpu]);

  // Main 60fps requestAnimationFrame loop for CPU execution + Virtual Devices
  useEffect(() => {
    let rafId = 0;
    let lastTime = performance.now();
    let stepAccMs = 0;

    const hasDevices = activeDevices.length > 0;
    if (!isRunning && !hasDevices) return;

    const loop = (now: number) => {
      const dtMs = Math.min(100, Math.max(0, now - lastTime));
      lastTime = now;

      let shouldUpdateCpu = false;

      if (hasDevices) {
        deviceManager.tick(dtMs);
      }

      if (isRunningRef.current) {
        const delay = stepDelayRef.current;

        if (delay <= 0) {
          const sr = cpu.runBatch(500);
          shouldUpdateCpu = true;
          const st = cpu.status;
          if (st === 'waiting_key') {
            wasRunningBeforeKeyRef.current = true;
            setIsRunning(false);
            setStatusMessage('Waiting for keyboard input — type into original screen.');
          } else if (st === 'halted') {
            setIsRunning(false);
            setStatusMessage(`Program halted cleanly (${cpu.stepCount} steps).`);
          } else if (st === 'error') {
            setIsRunning(false);
            setStatusMessage(`CPU Error: ${sr?.error ?? 'Execution fault'}`);
          } else if (sr?.stopConditionMatched) {
            setIsRunning(false);
            setStatusMessage(`Stopped: condition matched (${sr.stopConditionMatched})`);
          } else if (cpu.breakpoints.has(physAddr(cpu.regs.cs, cpu.regs.ip))) {
            setIsRunning(false);
            setStatusMessage(`Breakpoint hit at ${hex4(cpu.regs.cs)}:${hex4(cpu.regs.ip)}`);
          }
        } else {
          stepAccMs += dtMs;
          if (stepAccMs >= delay) {
            stepAccMs %= delay;
            const sr = cpu.step();
            shouldUpdateCpu = true;
            if (sr.status === 'waiting_key') {
              wasRunningBeforeKeyRef.current = true;
              setIsRunning(false);
              setStatusMessage('Waiting for keyboard input — type into original screen.');
            } else if (sr.status === 'halted') {
              setIsRunning(false);
              setStatusMessage(`Program halted cleanly (${cpu.stepCount} steps).`);
            } else if (sr.status === 'error') {
              setIsRunning(false);
              setStatusMessage(`CPU Error: ${sr.error ?? 'Execution fault'}`);
            } else if (sr.stopConditionMatched) {
              setIsRunning(false);
              setStatusMessage(`Stopped: condition matched (${sr.stopConditionMatched})`);
            } else if (cpu.breakpoints.has(physAddr(cpu.regs.cs, cpu.regs.ip))) {
              setIsRunning(false);
              setStatusMessage(`Breakpoint hit at ${hex4(cpu.regs.cs)}:${hex4(cpu.regs.ip)}`);
            }
          }
        }
      }

      if (shouldUpdateCpu) {
        setCpuVersion((v) => v + 1);
      }

      rafId = requestAnimationFrame(loop);
    };

    rafId = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(rafId);
  }, [isRunning, activeDevices.length, cpu, deviceManager]);

  // Global emu8086 keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setOpenEditorMenu(null);
        setOpenEmuMenu(null);
        setActiveModal(null);
        return;
      }
      if (activeModal) return;

      if (e.key === 'F1') {
        e.preventDefault();
        setActiveModal('reference');
      } else if (e.key === 'F4') {
        e.preventDefault();
        handleReload();
      } else if (e.key === 'F5') {
        e.preventDefault();
        handleEmulate();
      } else if (e.key === 'F7') {
        e.preventDefault();
        handleCompile();
      } else if (e.key === 'F8' && e.shiftKey) {
        e.preventDefault();
        handleStepOver();
      } else if (e.key === 'F8') {
        e.preventDefault();
        handleStep();
      } else if (e.key === 'F6') {
        e.preventDefault();
        handleStepBack();
      } else if (e.key === 'F10') {
        e.preventDefault();
        handleStepOver();
      } else if (e.key === 'F9') {
        e.preventDefault();
        handleToggleRun();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        triggerDownload(fileName.endsWith('.asm') ? fileName : `${fileName}.asm`, code, 'text/plain');
        setStatusMessage(`Saved ${fileName}`);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    activeModal,
    handleReload,
    handleEmulate,
    handleCompile,
    handleStep,
    handleStepBack,
    handleStepOver,
    handleToggleRun,
    fileName,
    code,
  ]);

  // Close menus on outside click
  useEffect(() => {
    if (!openEditorMenu && !openEmuMenu) return;
    const onDown = (e: MouseEvent) => {
      if (!(e.target as HTMLElement).closest('[data-menubar]')) {
        setOpenEditorMenu(null);
        setOpenEmuMenu(null);
      }
    };
    window.addEventListener('mousedown', onDown);
    return () => window.removeEventListener('mousedown', onDown);
  }, [openEditorMenu, openEmuMenu]);

  const handleSaveAsm = () => {
    const outName = fileName.endsWith('.asm') ? fileName : `${fileName}.asm`;
    triggerDownload(outName, code, 'text/plain');
    setStatusMessage(`Saved ${outName}`);
  };

  const handleDownloadBinary = () => {
    const res = compileResult?.ok ? compileResult : handleCompile();
    if (!res.ok) return;
    const base = fileName.replace(/\.asm$/i, '');
    const outName = `${base}.${res.format}`;
    triggerDownload(outName, new Uint8Array(res.binary));
    setStatusMessage(`Downloaded ${outName} (${res.binary.length} bytes)`);
  };

  const handleOpenDiskFile = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      const text = typeof reader.result === 'string' ? reader.result : '';
      setCode(text);
      setFileName(file.name);
      setCompileResult(null);
      setStatusMessage(`Opened ${file.name}`);
    };
    reader.readAsText(file);
    e.target.value = '';
  };

  const handleLoadTemplate = (tpl: AsmTemplate) => {
    setIsRunning(false);
    setCode(tpl.code);
    setFileName(`untitled_${tpl.id}.asm`);
    setCompileResult(null);
    setLoadedProgram(null);
    setWinEditor(true);
    focusWin('editor');
    setStatusMessage(`Created new file from ${tpl.name}.`);
  };

  const handleLoadExample = (ex: AsmExample, emulateImmediately: boolean) => {
    setIsRunning(false);
    setCode(ex.code);
    const name = `${ex.id}.asm`;
    setFileName(name);
    setCompileResult(null);
    if (emulateImmediately) {
      handleEmulate(ex.code, name);
    } else {
      setLoadedProgram(null);
      setStatusMessage(`Loaded example: ${ex.name}`);
    }
  };

  const handleUpdateReg = (key: keyof RegisterState, value: number) => {
    cpu.regs[key] = value & 0xffff;
    bumpCpu();
  };

  const handleToggleBreakpoint = (phys: number) => {
    if (cpu.breakpoints.has(phys)) cpu.breakpoints.delete(phys);
    else cpu.breakpoints.add(phys);
    bumpCpu();
  };

  const toggleDevice = (id: VirtualDeviceId) => {
    if (deviceManager.isActive(id)) deviceManager.deactivate(id);
    else deviceManager.activate(id);
  };

  const openAuxPanelTab = (tab: AuxTab) => {
    if (showAux && auxTab === tab) {
      setShowAux(false);
    } else {
      setAuxTab(tab);
      setShowAux(true);
    }
  };

  const toggleBookmark = (line: number) => {
    setBookmarks((prev) => {
      const next = new Set(prev);
      if (next.has(line)) next.delete(line);
      else next.add(line);
      return next;
    });
  };

  const activeSourceLine = useMemo(() => {
    if (!loadedProgram) return null;
    const p = physAddr(cpu.regs.cs, cpu.regs.ip);
    return loadedProgram.addrToLine.get(p) ?? null;
  }, [loadedProgram, cpu.regs.cs, cpu.regs.ip, cpuVersion]);

  const engineTag = rustHealth.online ? 'Native Rust Engine' : 'Native Rust / JS Engine';
  const isClassic = theme === 'classic';

  // ============================================================================
  // Reusable Classic Win32 `frmMain` (Code Editor Window)
  // ============================================================================
  const renderFrmMain = () => (
    <div
      className="flex flex-col h-full w-full min-h-0 overflow-hidden"
      style={{ backgroundColor: 'var(--bg-panel)', color: 'var(--text-main)' }}
    >
      {/* Classic Win32 Editor Menu Bar: file | edit | bookmarks | assembler | emulator | math | ascii codes | help */}
      <div
        data-menubar
        className="flex flex-wrap items-center justify-between px-1 py-[1px] border-b select-none shrink-0 relative z-40"
        style={{
          backgroundColor: 'var(--bg-face)',
          borderColor: 'var(--border-main)',
        }}
      >
        <div className="flex items-center flex-wrap">
          {(
            [
              { id: 'file', label: 'File' },
              { id: 'edit', label: 'Edit' },
              { id: 'view', label: 'View' },
              { id: 'run', label: 'Run' },
              { id: 'tools', label: 'Tools' },
              { id: 'help', label: 'Help' },
            ] as const
          ).map((m) => (
            <div key={m.id} className="relative">
              <button
                type="button"
                onClick={() => {
                  setOpenEmuMenu(null);
                  setOpenEditorMenu(openEditorMenu === m.id ? null : m.id);
                }}
                className={`win32-menubar-item ${openEditorMenu === m.id ? 'win32-menubar-item-open' : ''}`}
              >
                {m.label}
              </button>

              {openEditorMenu === m.id && (
                <div className="win32-menu-dropdown absolute left-0 top-full w-56 z-50">
                  {m.id === 'file' && (
                    <>
                      <MenuBtn label="New / choose template..." onClick={() => { setActiveModal('templates'); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Open..." onClick={() => { fileInputRef.current?.click(); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Examples..." onClick={() => { setActiveModal('examples'); setOpenEditorMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="Save" shortcut="Ctrl+S" onClick={() => { handleSaveAsm(); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Export binary (.com/.exe/.bin)" onClick={() => { handleDownloadBinary(); setOpenEditorMenu(null); }} />
                    </>
                  )}
                  {m.id === 'edit' && (
                    <>
                      <MenuBtn
                        label="Copy all source"
                        onClick={() => {
                          navigator.clipboard?.writeText(code);
                          setStatusMessage('Source copied to clipboard.');
                          setOpenEditorMenu(null);
                        }}
                      />
                      <MenuBtn
                        label="Uppercase source"
                        onClick={() => {
                          setCode((c) => c.toUpperCase());
                          setOpenEditorMenu(null);
                        }}
                      />
                      <MenuBtn
                        label="Lowercase source"
                        onClick={() => {
                          setCode((c) => c.toLowerCase());
                          setOpenEditorMenu(null);
                        }}
                      />
                    </>
                  )}
                  {m.id === 'view' && (
                    <>
                      <MenuBtn
                        label={showLineNumbers ? '✓ Line numbers' : 'Line numbers'}
                        onClick={() => { setShowLineNumbers((v) => !v); setOpenEditorMenu(null); }}
                      />
                      <MenuDivider />
                      <MenuBtn label="Show emulator" onClick={() => { setWinEmulator(true); focusWin('emulator'); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Show editor & emulator" onClick={() => { setWinEditor(true); setWinEmulator(true); setOpenEditorMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="Toggle bookmark on line 1" shortcut="Ctrl+F2" onClick={() => { toggleBookmark(1); setOpenEditorMenu(null); }} />
                      <MenuBtn
                        label="Jump to first bookmark"
                        onClick={() => {
                          const first = Array.from(bookmarks).sort((a, b) => a - b)[0];
                          if (first) setJumpToLine({ line: first, nonce: Date.now() });
                          setOpenEditorMenu(null);
                        }}
                      />
                      <MenuBtn label="Clear all bookmarks" onClick={() => { setBookmarks(new Set()); setOpenEditorMenu(null); }} />
                    </>
                  )}
                  {m.id === 'run' && (
                    <>
                      <MenuBtn label="Compile" shortcut="F7" onClick={() => { handleCompile(); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Compile and load in the emulator" shortcut="F5" onClick={() => { handleEmulate(); setOpenEditorMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="Reset emulator and RAM" onClick={() => { handleResetCpu(); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Download compiled executable" onClick={() => { handleDownloadBinary(); setOpenEditorMenu(null); }} />
                    </>
                  )}
                  {m.id === 'tools' && (
                    <>
                      <MenuBtn label="Multi base calculator" onClick={() => { setActiveModal('calculator'); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Base convertor" onClick={() => { setActiveModal('converter'); setOpenEditorMenu(null); }} />
                      <MenuBtn label="ASCII codes" onClick={() => { setActiveModal('ascii'); setOpenEditorMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="Options..." onClick={() => { setActiveModal('options'); setOpenEditorMenu(null); }} />
                    </>
                  )}
                  {m.id === 'help' && (
                    <>
                      <MenuBtn label="Documentation and tutorials" shortcut="F1" onClick={() => { setActiveModal('reference'); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Start the tutorial" onClick={() => { setTourStep(0); setOpenEditorMenu(null); }} />
                      <MenuBtn label="Welcome window" onClick={() => { setActiveModal('welcome'); setOpenEditorMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="About..." onClick={() => { setActiveModal('about'); setOpenEditorMenu(null); }} />
                    </>
                  )}
                </div>
              )}
            </div>
          ))}
        </div>
      </div>

      {/* Classic Win32 Editor Toolbar (Icon Top + Lowercase Caption Underneath) */}
      <div
        className="flex flex-wrap items-center gap-0.5 px-1.5 py-1 border-b select-none shrink-0"
        style={{
          backgroundColor: 'var(--bg-toolbar)',
          borderColor: 'var(--border-main)',
        }}
      >
        <Win32ToolBtn icon={FilePlus2} iconColor="#0055aa" label="New" onClick={() => setActiveModal('templates')} />
        <Win32ToolBtn icon={Upload} iconColor="#b07000" label="Open" onClick={() => fileInputRef.current?.click()} />
        <Win32ToolBtn icon={Save} iconColor="#0040a0" label="Save" onClick={handleSaveAsm} />

        <div className="win32-sep" />

        <Win32ToolBtn icon={Hammer} iconColor="#604000" label="Compile" title="Assemble (F7)" tourId="compile" onClick={handleCompile} />
        <Win32ToolBtn
          icon={Play}
          iconColor="#008000"
          label="Emulate"
          title="Compile & Launch Emulator (F5)"
          tourId="emulate"
          onClick={() => handleEmulate()}
        />

        <div className="win32-sep" />

        <Win32ToolBtn icon={FolderOpen} iconColor="#c08000" label="Examples" onClick={() => setActiveModal('examples')} />
        <Win32ToolBtn icon={HelpCircle} iconColor="#0050b0" label="Help" onClick={() => setActiveModal('reference')} />
      </div>

      {/* Editor Body */}
      <div className="flex-1 min-h-0 p-1 flex flex-col">
        <CodeEditor
          code={code}
          onChange={setCode}
          errors={compileResult?.errors ?? []}
          symbols={compileResult?.symbols ?? []}
          activeLine={activeSourceLine}
          jumpToLine={jumpToLine}
          bookmarks={bookmarks}
          onToggleBookmark={toggleBookmark}
          showLineNumbers={showLineNumbers}
          fontSize={editorFontSize}
          onCompile={handleCompile}
          onEmulate={() => handleEmulate()}
          onSave={handleSaveAsm}
          onStatus={setStatusMessage}
          theme={theme}
        />
      </div>
    </div>
  );

  // ============================================================================
  // Reusable Classic Win32 `frmEmulation` (3-Column Emulator Window)
  // ============================================================================
  const renderFrmEmulation = () => (
    <div
      className="flex flex-col h-full w-full min-w-0 min-h-0 overflow-hidden"
      style={{ backgroundColor: 'var(--bg-panel)', color: 'var(--text-main)' }}
    >
      {/* Classic Win32 Emulator Menu Bar: file | math | debug | view | external | virtual devices | virtual drive | help */}
      <div
        data-menubar
        className="flex flex-wrap items-center justify-between px-1 py-[1px] border-b select-none shrink-0 relative z-40"
        style={{
          backgroundColor: 'var(--bg-face)',
          borderColor: 'var(--border-main)',
        }}
      >
        <div className="flex items-center flex-wrap">
          {(
            [
              { id: 'file', label: 'file' },
              { id: 'math', label: 'math' },
              { id: 'debug', label: 'debug' },
              { id: 'view', label: 'view' },
              { id: 'external', label: 'external' },
              { id: 'devices', label: 'virtual devices' },
              { id: 'vdrive', label: 'virtual drive' },
              { id: 'help', label: 'help' },
            ] as const
          ).map((m) => (
            <div key={m.id} className="relative">
              <button
                type="button"
                onClick={() => {
                  setOpenEditorMenu(null);
                  setOpenEmuMenu(openEmuMenu === m.id ? null : m.id);
                }}
                className={`win32-menubar-item ${openEmuMenu === m.id ? 'win32-menubar-item-open' : ''}`}
              >
                {m.label}
                {m.id === 'devices' && activeDevices.length > 0 ? ` (${activeDevices.length})` : ''}
              </button>

              {openEmuMenu === m.id && (
                <div className="win32-menu-dropdown absolute left-0 top-full w-60 z-50">
                  {m.id === 'file' && (
                    <>
                      <MenuBtn label="reload" shortcut="F4" onClick={() => { handleReload(); setOpenEmuMenu(null); }} />
                      <MenuBtn label="examples..." onClick={() => { setActiveModal('examples'); setOpenEmuMenu(null); }} />
                      <MenuBtn label="reset emulator and ram" onClick={() => { handleResetCpu(); setOpenEmuMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="open editor (frmMain)" onClick={() => { setWinEditor(true); focusWin('editor'); setOpenEmuMenu(null); }} />
                      <MenuBtn label="close the emulator" onClick={() => { setIsRunning(false); setWinEmulator(false); setOpenEmuMenu(null); }} />
                    </>
                  )}
                  {m.id === 'math' && (
                    <>
                      <MenuBtn label="multi base calculator" onClick={() => { setActiveModal('calculator'); setOpenEmuMenu(null); }} />
                      <MenuBtn label="base convertor" onClick={() => { setActiveModal('converter'); setOpenEmuMenu(null); }} />
                      <MenuBtn label="ascii codes" onClick={() => { setActiveModal('ascii'); setOpenEmuMenu(null); }} />
                    </>
                  )}
                  {m.id === 'debug' && (
                    <>
                      <MenuBtn label="single step" shortcut="F8" onClick={() => { handleStep(); setOpenEmuMenu(null); }} />
                      <MenuBtn label="step over" shortcut="Shift+F8" onClick={() => { handleStepOver(); setOpenEmuMenu(null); }} />
                      <MenuBtn label="step back" shortcut="F6" disabled={!loadedProgram || !cpu.canStepBack} onClick={() => { handleStepBack(); setOpenEmuMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label={isRunning ? 'pause' : 'run'} shortcut="F9" onClick={() => { handleToggleRun(); setOpenEmuMenu(null); }} />
                      <MenuBtn label="stop" onClick={() => { handleStop(); setOpenEmuMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn
                        label="stop on condition..."
                        onClick={() => {
                          setAuxTab('stop');
                          setShowAux(true);
                          setOpenEmuMenu(null);
                        }}
                      />
                      <MenuBtn
                        label="clear all breakpoints"
                        onClick={() => {
                          cpu.breakpoints.clear();
                          bumpCpu();
                          setOpenEmuMenu(null);
                        }}
                      />
                    </>
                  )}
                  {m.id === 'view' && (
                    <>
                      <MenuBtn label={showScreen ? '✓ original screen' : 'original screen'} onClick={() => { setShowScreen((v) => !v); setOpenEmuMenu(null); }} />
                      <MenuBtn label={showSource ? '✓ original source code' : 'original source code'} onClick={() => { setShowSource((v) => !v); setOpenEmuMenu(null); }} />
                      <MenuBtn label={showFlags ? '✓ flags' : 'flags'} onClick={() => { setShowFlags((v) => !v); setOpenEmuMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="variables" onClick={() => { setAuxTab('vars'); setShowAux(true); setOpenEmuMenu(null); }} />
                      <MenuBtn label="stack" onClick={() => { setAuxTab('stack'); setShowAux(true); setOpenEmuMenu(null); }} />
                      <MenuBtn label="memory (aux)" onClick={() => { setAuxTab('memory'); setShowAux(true); setOpenEmuMenu(null); }} />
                      <MenuBtn label="debug log (debug.exe)" onClick={() => { setAuxTab('cli'); setShowAux(true); setOpenEmuMenu(null); }} />
                      <MenuBtn label="symbol table & listing" onClick={() => { setAuxTab('listing'); setShowAux(true); setOpenEmuMenu(null); }} />
                      <MenuBtn label="lexical flag analyser..." onClick={() => { setActiveModal('flag_analyzer'); setOpenEmuMenu(null); }} />
                    </>
                  )}
                  {m.id === 'external' && (
                    <>
                      <MenuBtn label="download executable binary" onClick={() => { handleDownloadBinary(); setOpenEmuMenu(null); }} />
                      <MenuBtn label="probe native rust engine (/api/health)" onClick={() => { probeRustBackend(); setOpenEmuMenu(null); }} />
                    </>
                  )}
                  {m.id === 'devices' && (
                    <>
                      {ALL_DEVICE_IDS.map((id) => {
                        const active = deviceManager.isActive(id);
                        return (
                          <button
                            key={id}
                            type="button"
                            onClick={() => toggleDevice(id)}
                            className="win32-menu-item"
                          >
                            <span>
                              {DEVICE_EXE_NAMES[id]} ({DEVICE_METADATA[id].title})
                            </span>
                            {active && <Check className="w-3 h-3 shrink-0" />}
                          </button>
                        );
                      })}
                      <MenuDivider />
                      <MenuBtn
                        label={floatingDevices ? '✓ floating device windows' : 'floating device windows'}
                        onClick={() => setFloatingDevices((f) => !f)}
                      />
                      <MenuBtn
                        label="close all devices"
                        onClick={() => {
                          for (const id of activeDevices) deviceManager.deactivate(id);
                          setOpenEmuMenu(null);
                        }}
                      />
                    </>
                  )}
                  {m.id === 'vdrive' && (
                    <>
                      <MenuBtn
                        label="virtual floppy FLOPPY_0 (1.44MB)"
                        onClick={() => {
                          setStatusMessage('Virtual floppy FLOPPY_0 ready (INT 13h disk services active).');
                          setOpenEmuMenu(null);
                        }}
                      />
                      <MenuBtn
                        label="load boot template (0000:7C00)"
                        onClick={() => {
                          setActiveModal('templates');
                          setOpenEmuMenu(null);
                        }}
                      />
                    </>
                  )}
                  {m.id === 'help' && (
                    <>
                      <MenuBtn label="documentation and tutorials" shortcut="F1" onClick={() => { setActiveModal('reference'); setOpenEmuMenu(null); }} />
                      <MenuBtn label="start the tutorial" onClick={() => { setTourStep(0); setOpenEmuMenu(null); }} />
                      <MenuBtn label="options..." onClick={() => { setActiveModal('options'); setOpenEmuMenu(null); }} />
                      <MenuDivider />
                      <MenuBtn label="about..." onClick={() => { setActiveModal('about'); setOpenEmuMenu(null); }} />
                    </>
                  )}
                </div>
              )}
            </div>
          ))}
        </div>
      </div>

      {/* Exact Original `frmEmulation` Toolbar:
          reload | single step | step back | step over | run | step delay ms: [input] |
          screen | source | reset | aux | vars | debug | flags | stack */}
      <div
        className="flex flex-wrap items-center gap-0.5 px-1.5 py-1 border-b select-none shrink-0"
        style={{
          backgroundColor: 'var(--bg-toolbar)',
          borderColor: 'var(--border-main)',
        }}
      >
        <Win32ToolBtn icon={RotateCcw} iconColor="#0055aa" label="reload" title="Reload program (F4)" onClick={handleReload} />
        <Win32ToolBtn icon={StepForward} iconColor="#006600" label="single step" title="Single Step (F8)" tourId="step" onClick={handleStep} />
        <Win32ToolBtn
          icon={StepBack}
          iconColor="#804000"
          label="step back"
          title="Step Back (F6)"
          tourId="stepback"
          disabled={!loadedProgram || !cpu.canStepBack}
          onClick={handleStepBack}
        />
        <Win32ToolBtn icon={SkipForward} iconColor="#006080" label="step over" title="Step Over (Shift+F8 / F10)" onClick={handleStepOver} />
        <Win32ToolBtn
          icon={isRunning ? Pause : Play}
          iconColor={isRunning ? '#b00000' : '#008000'}
          label={isRunning ? 'stop' : 'run'}
          title="Run / Stop (F9)"
          pressed={isRunning}
          onClick={handleToggleRun}
        />
        {isRunning && (
          <Win32ToolBtn icon={Square} iconColor="#b00000" label="halt" title="Stop execution" onClick={handleStop} />
        )}

        <div className="win32-sep" />

        {/* step delay ms: [input] */}
        <label className="flex flex-col items-center justify-center px-1 gap-0.5 text-[10px]">
          <span style={{ color: 'var(--text-muted)' }}>step delay ms:</span>
          <input
            type="number"
            min={0}
            max={2000}
            step={10}
            value={stepDelayMs}
            onChange={(e) => setStepDelayMs(Math.max(0, Math.min(2000, Number(e.target.value) || 0)))}
            className="win32-sunken w-14 h-[19px] px-1 font-mono text-[11px] text-center outline-none"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--text-main)' }}
          />
        </label>

        <div className="win32-sep" />

        <Win32ToolBtn
          icon={Monitor}
          iconColor="#004080"
          label="screen"
          title="Toggle original screen (80x25 / VGA)"
          pressed={showScreen}
          onClick={() => setShowScreen((s) => !s)}
        />
        <Win32ToolBtn
          icon={FileCode2}
          iconColor="#005000"
          label="source"
          title="Toggle original source code"
          pressed={showSource}
          onClick={() => setShowSource((s) => !s)}
        />
        <Win32ToolBtn
          icon={RefreshCw}
          iconColor="#900000"
          label="reset"
          title="Reset CPU and RAM"
          onClick={handleResetCpu}
        />
        <Win32ToolBtn
          icon={Binary}
          iconColor="#500080"
          label="aux"
          title="Memory Hex Editor (AUX)"
          pressed={showAux && auxTab === 'memory'}
          onClick={() => openAuxPanelTab('memory')}
        />
        <Win32ToolBtn
          icon={Variable}
          iconColor="#804000"
          label="vars"
          title="Variables Viewer"
          pressed={showAux && auxTab === 'vars'}
          onClick={() => openAuxPanelTab('vars')}
        />
        <Win32ToolBtn
          icon={Terminal}
          iconColor="#202020"
          label="debug"
          title="Debug Log / CLI"
          pressed={showAux && auxTab === 'cli'}
          onClick={() => openAuxPanelTab('cli')}
        />
        <Win32ToolBtn
          icon={Flag}
          iconColor="#a00000"
          label="flags"
          title="Toggle Flags box"
          pressed={showFlags}
          onClick={() => setShowFlags((f) => !f)}
        />
        <Win32ToolBtn
          icon={Layers}
          iconColor="#005080"
          label="stack"
          title="Stack Viewer"
          pressed={showAux && auxTab === 'stack'}
          onClick={() => openAuxPanelTab('stack')}
        />
      </div>

      {/* ==================================================================== */}
      {/* EXACT 3-COLUMN MAIN BODY OF ORIGINAL `frmEmulation`                  */}
      {/* Col 1 (~195px): Registers + Flags                                    */}
      {/* Col 2 (~390px): Raw Memory Strip + Disassembler List                 */}
      {/* Col 3 (flex-1): Original Source Code + Original Screen + Aux Panels  */}
      {/* ==================================================================== */}
      <div className="flex-1 min-h-0 flex gap-1.5 p-1.5 overflow-hidden">
        {/* Column 1 (Left, ~195px): Registers GroupBox & Flags Box */}
        <div className="w-[195px] shrink-0 min-h-0 overflow-hidden">
          <RegistersPanel
            regs={cpu.regs}
            prevRegs={cpu.prevRegs}
            onUpdateReg={handleUpdateReg}
            onOpenFlagAnalyzer={() => setActiveModal('flag_analyzer')}
            showFlags={showFlags}
            theme={theme}
          />
        </div>

        {/* Column 2 (Middle, ~390px): Raw Memory Strip + Disassembler List */}
        <div className="w-[390px] shrink-0 min-h-0 overflow-hidden">
          <DisassemblyPanel
            cpu={cpu}
            program={loadedProgram}
            sourceCode={code}
            version={cpuVersion}
            onToggleBreakpoint={handleToggleBreakpoint}
            onCpuMutate={bumpCpu}
            onStopWaitingInput={handleStop}
            theme={theme}
          />
        </div>

      </div>
    </div>
  );

  return (
    <div
      className={`${
        theme === 'classic' ? 'theme-classic' : 'theme-studio'
      } h-screen w-screen flex flex-col overflow-hidden`}
      style={{
        backgroundColor: 'var(--bg-app)',
        color: 'var(--text-main)',
      }}
    >
      <input
        ref={fileInputRef}
        type="file"
        accept=".asm,.inc,.txt"
        onChange={handleOpenDiskFile}
        className="hidden"
      />

      {/* ==================================================================== */}
      {/* WINDOWED WIN95 DESKTOP (draggable frmMain, frmEmulation, inspectors)  */}
      {/* ==================================================================== */}
      <main className="flex-1 min-h-0 relative overflow-hidden" style={{ backgroundColor: 'var(--bg-app)' }}>
        {winEditor && (
          <FloatingWindow
            title={`RetroProc - assembler and microprocessor emulator - ${fileName}`}
            icon={<Cpu className="w-3.5 h-3.5 text-yellow-200" />}
            z={zIndexOf('editor')}
            focused={zorder[zorder.length - 1] === 'editor'}
            onFocus={() => focusWin('editor')}
            onClose={() => setWinEditor(false)}
            defaultPos={{ x: 6, y: 6 }}
            width={558}
            height={Math.max(300, window.innerHeight - 320)}
            scroll={false}
          >
            {renderFrmMain()}
          </FloatingWindow>
        )}

        {winEmulator && (
          <FloatingWindow
            title={`emulator: ${hex4(cpu.regs.cs)}:${hex4(cpu.regs.ip)} - [RetroProc ${rustHealth.online ? 'Native Rust' : 'Web'}]`}
            icon={<Bug className="w-3.5 h-3.5 text-yellow-200" />}
            z={zIndexOf('emulator')}
            focused={zorder[zorder.length - 1] === 'emulator'}
            onFocus={() => focusWin('emulator')}
            onClose={() => {
              setIsRunning(false);
              setWinEmulator(false);
            }}
            defaultPos={{ x: 570, y: 6 }}
            width={640}
            height={Math.max(300, window.innerHeight - 320)}
            scroll={false}
          >
            {renderFrmEmulation()}
          </FloatingWindow>
        )}

        {showSource && (
          <FloatingWindow
            title="original source code"
            z={zIndexOf('source')}
            focused={zorder[zorder.length - 1] === 'source'}
            onFocus={() => focusWin('source')}
            onClose={() => setShowSource(false)}
            defaultPos={{ x: 8, y: window.innerHeight - 300 }}
            width={320}
            height={236}
            scroll={false}
          >
            <div className="h-full p-1">
              <OriginalSourcePanel
                cpu={cpu}
                program={loadedProgram}
                sourceCode={code}
                version={cpuVersion}
                onToggleBreakpoint={handleToggleBreakpoint}
                theme={theme}
              />
            </div>
          </FloatingWindow>
        )}

        {showScreen && (
          <DraggablePane z={zIndexOf('screen')} onFocus={() => focusWin('screen')} defaultPos={{ x: 918, y: window.innerHeight - 320 }} width={352}>
            <ScreenPanel
              cpu={cpu}
              version={cpuVersion}
              onKeySent={handleScreenKeySent}
              onCpuMutate={bumpCpu}
              onClose={() => setShowScreen(false)}
              compact
              theme={theme}
            />
          </DraggablePane>
        )}

        {showAux && (
          <DraggablePane z={zIndexOf('aux')} onFocus={() => focusWin('aux')} defaultPos={{ x: 348, y: window.innerHeight - 300 }} width={470}>
            <AuxPanels
              cpu={cpu}
              program={loadedProgram}
              version={cpuVersion}
              onCpuMutate={bumpCpu}
              onDownloadBinary={handleDownloadBinary}
              activeTab={auxTab}
              onTabChange={setAuxTab}
              onClose={() => setShowAux(false)}
              theme={theme}
            />
          </DraggablePane>
        )}
      </main>

      {/* ==================================================================== */}
      {/* CLASSIC WIN32 SUNKEN STATUS BAR                                      */}
      {/* ==================================================================== */}
      <footer
        className="flex items-center justify-between gap-1.5 px-1.5 py-[3px] border-t text-[10.5px] font-mono select-none shrink-0"
        style={{
          backgroundColor: 'var(--bg-face)',
          borderColor: 'var(--border-light)',
          color: 'var(--text-main)',
        }}
      >
        <div className="win32-sunken-thin flex-1 px-1.5 py-[1px] truncate">
          {statusMessage}
          {rustVerify && (
            <span
              className="ml-2 font-bold"
              style={{ color: rustVerify.ok ? (isClassic ? '#006600' : '#34d399') : '#b00000' }}
            >
              [Rust: {rustVerify.ok ? `${rustVerify.byteCount ?? '?'}B${rustVerify.matchedJs ? ' 100% match' : ''}` : 'err'}]
            </span>
          )}
        </div>

        <div className="win32-sunken-thin px-1.5 py-[1px] shrink-0">
          CS:IP {hex4(cpu.regs.cs)}:{hex4(cpu.regs.ip)}
        </div>

        <div className="win32-sunken-thin px-1.5 py-[1px] shrink-0">
          steps: {cpu.stepCount}
        </div>

        <div
          className="win32-sunken-thin px-1.5 py-[1px] shrink-0 font-bold uppercase"
          style={{
            color:
              cpu.status === 'waiting_key'
                ? '#b06000'
                : cpu.status === 'error'
                ? '#b00000'
                : isRunning
                ? '#007000'
                : 'var(--accent)',
          }}
        >
          {isRunning ? 'running' : cpu.status.replace('_', ' ')}
        </div>

        <button
          type="button"
          onClick={probeRustBackend}
          title="Click to re-check Native Rust Engine (/api/health)"
          className="win32-sunken-thin px-1.5 py-[1px] shrink-0 cursor-pointer border-0 bg-transparent font-mono text-[10.5px]"
          style={{
            color: rustHealth.online
              ? isClassic
                ? '#006600'
                : '#34d399'
              : 'var(--text-muted)',
          }}
        >
          {rustHealth.online ? `● Rust ${rustHealth.latencyMs ?? 1}ms` : '○ JS Engine'}
        </button>
      </footer>

      {/* ==================================================================== */}
      {/* WINDOWS: SWITCHER BAR (open/focus each window, like the desktop app)  */}
      {/* ==================================================================== */}
      <div
        className="flex items-center gap-1 px-1.5 py-[3px] border-t shrink-0 overflow-x-auto"
        style={{ backgroundColor: 'var(--bg-face)', borderColor: 'var(--border-light)' }}
      >
        <span className="text-[10.5px] font-bold px-1 shrink-0">Windows:</span>
        {(
          [
            { label: 'main', open: winEditor, on: () => { setWinEditor((v) => !v); focusWin('editor'); } },
            { label: 'emulator', open: winEmulator, on: () => { setWinEmulator((v) => !v); focusWin('emulator'); } },
            { label: 'screen', open: showScreen, on: () => { setShowScreen((v) => !v); focusWin('screen'); } },
            { label: 'source', open: showSource, on: () => { setShowSource((v) => !v); focusWin('source'); } },
            { label: 'flags', open: showFlags, on: () => setShowFlags((v) => !v) },
            { label: 'vars', open: showAux && auxTab === 'vars', on: () => { setAuxTab('vars'); setShowAux(true); focusWin('aux'); } },
            { label: 'stack', open: showAux && auxTab === 'stack', on: () => { setAuxTab('stack'); setShowAux(true); focusWin('aux'); } },
            { label: 'memory', open: showAux && auxTab === 'memory', on: () => { setAuxTab('memory'); setShowAux(true); focusWin('aux'); } },
            { label: 'debug', open: showAux && auxTab === 'cli', on: () => { setAuxTab('cli'); setShowAux(true); focusWin('aux'); } },
            { label: 'ascii', open: activeModal === 'ascii', on: () => setActiveModal('ascii') },
          ] as const
        ).map((w) => (
          <button
            key={w.label}
            type="button"
            onClick={w.on}
            className={`win32-btn px-2 py-[1px] text-[10.5px] shrink-0 ${w.open ? 'win32-btn-active font-bold' : ''}`}
          >
            {w.label}
          </button>
        ))}
        {activeDevices.length > 0 && (
          <span className="shrink-0 w-px h-4 mx-0.5" style={{ backgroundColor: 'var(--border-main)' }} />
        )}
        {activeDevices.map((id) => (
          <button
            key={id}
            type="button"
            onClick={() => deviceManager.deactivate(id)}
            title="Active device — click to close its window"
            className="win32-btn win32-btn-active font-bold px-2 py-[1px] text-[10.5px] shrink-0"
          >
            {DEVICE_METADATA[id]?.title ?? id}
          </button>
        ))}
      </div>

      {/* ==================================================================== */}
      {/* FLOATING VIRTUAL HARDWARE DEVICE WINDOWS                             */}
      {/* ==================================================================== */}
      {floatingDevices &&
        activeDevices.map((id, idx) => (
          <DeviceWindow
            key={id}
            deviceId={id}
            manager={deviceManager}
            onClose={() => deviceManager.deactivate(id)}
            floating
            defaultPosition={{
              x: Math.max(40, window.innerWidth - 380 - idx * 28),
              y: 90 + idx * 32,
            }}
          />
        ))}

      {/* ==================================================================== */}
      {/* CLASSIC WIN32 DIALOGS                                                */}
      {/* ==================================================================== */}
      {activeModal === 'templates' && (
        <TemplatesModal onClose={() => setActiveModal(null)} onSelect={handleLoadTemplate} />
      )}
      {activeModal === 'examples' && (
        <ExamplesModal onClose={() => setActiveModal(null)} onLoad={handleLoadExample} />
      )}
      {activeModal === 'calculator' && (
        <CalculatorModal onClose={() => setActiveModal(null)} />
      )}
      {activeModal === 'converter' && (
        <BaseConverterModal onClose={() => setActiveModal(null)} />
      )}
      {activeModal === 'ascii' && (
        <AsciiTableModal onClose={() => setActiveModal(null)} />
      )}
      {activeModal === 'options' && (
        <OptionsModal
          onClose={() => setActiveModal(null)}
          theme={theme}
          onChangeTheme={setTheme}
          showLineNumbers={showLineNumbers}
          onChangeShowLineNumbers={setShowLineNumbers}
          fontSize={editorFontSize}
          onChangeFontSize={setEditorFontSize}
          rustHealth={rustHealth}
          onRecheckRust={probeRustBackend}
        />
      )}
      {activeModal === 'reference' && (
        <ReferenceModal
          onClose={() => setActiveModal(null)}
          onLoadCode={(snippet, name) => {
            setCode(snippet);
            if (name) setFileName(name);
            handleEmulate(snippet, name);
          }}
        />
      )}
      {activeModal === 'flag_analyzer' && (
        <FlagAnalyzerModal flags={cpu.regs.flags} onClose={() => setActiveModal(null)} />
      )}
      {activeModal === 'about' && (
        <AboutModal rustHealth={rustHealth} onClose={() => setActiveModal(null)} />
      )}
      {activeModal === 'welcome' && (
        <WelcomeModal
          onClose={() => setActiveModal(null)}
          onStartTutorial={() => setTourStep(0)}
          onExamples={() => setActiveModal('examples')}
          onDocs={() => setActiveModal('reference')}
        />
      )}
      {tourStep !== null && (
        <Tutorial
          step={tourStep}
          onStep={setTourStep}
          onEnd={() => setTourStep(null)}
          onSetView={(v) => {
            if (v === 'emulator') {
              setWinEmulator(true);
              focusWin('emulator');
            } else {
              setWinEditor(true);
              focusWin('editor');
            }
          }}
          onLoadCode={(c) => setCode(c)}
        />
      )}
    </div>
  );
};

// ============================================================================
// Helper Subcomponents
// ============================================================================

const Win32ToolBtn: React.FC<{
  icon: React.ComponentType<{ className?: string; style?: React.CSSProperties }>;
  iconColor?: string;
  label: string;
  title?: string;
  pressed?: boolean;
  disabled?: boolean;
  tourId?: string;
  onClick: () => void;
}> = ({ icon: Icon, iconColor, label, title, pressed = false, disabled = false, tourId, onClick }) => (
  <button
    type="button"
    disabled={disabled}
    title={title ?? label}
    data-tour={tourId}
    onClick={onClick}
    className={`win32-toolbtn ${pressed ? 'win32-toolbtn-pressed font-bold' : ''}`}
  >
    <Icon className="w-4 h-4 shrink-0" style={iconColor ? { color: iconColor } : undefined} />
    <span className="whitespace-nowrap">{label}</span>
  </button>
);

const MenuBtn: React.FC<{
  label: string;
  shortcut?: string;
  disabled?: boolean;
  onClick: () => void;
}> = ({ label, shortcut, disabled = false, onClick }) => (
  <button type="button" disabled={disabled} onClick={onClick} className="win32-menu-item">
    <span>{label}</span>
    {shortcut && <span className="text-[10px] opacity-75 font-mono">{shortcut}</span>}
  </button>
);

const MenuDivider: React.FC = () => <div className="win32-menu-divider" />;

export default App;
