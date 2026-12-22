import React, { useEffect, useLayoutEffect, useState } from 'react';
import { GraduationCap, Lightbulb } from 'lucide-react';

type ViewMode = 'editor' | 'emulator' | 'split';

/** A small content-sized Win95 dialog (independent of the tall ModalShell). */
const Dialog: React.FC<{ title: string; onClose: () => void; children: React.ReactNode }> = ({
  title,
  onClose,
  children,
}) => (
  <div
    className="fixed inset-0 z-[60] bg-black/45 flex items-center justify-center p-4"
    onMouseDown={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
  >
    <div
      className="win32-raised shadow-2xl"
      style={{ backgroundColor: 'var(--bg-panel)', color: 'var(--text-main)' }}
    >
      <div className="win32-titlebar flex items-center justify-between px-2 py-1">
        <div className="flex items-center gap-1.5">
          <GraduationCap className="w-3.5 h-3.5 text-white" />
          <span className="truncate">{title}</span>
        </div>
        <button type="button" onClick={onClose} className="win32-winbtn" aria-label="Close dialog" title="Close">
          ×
        </button>
      </div>
      {children}
    </div>
  </div>
);

// ---------------------------------------------------------------------------
// Welcome window
// ---------------------------------------------------------------------------

const TIPS = [
  'Start typing a mnemonic and a completion list appears — press Tab to accept it.',
  'F2 renames a label or variable everywhere at once.',
  'F12 jumps to where the label or variable under the caret is defined.',
  'Type .com on an empty line and press Tab to drop in a whole program.',
  'Step Back takes back the last instruction, with its registers and memory.',
  'Rest the caret on a line to read its hint: an interrupt or a number in hex.',
  'Alt+Shift+F lines the code up. The program keeps its bytes.',
  'A program that ends with RET or INT 20h does not run on into its data.',
];

export const WelcomeModal: React.FC<{
  onClose: () => void;
  onStartTutorial: () => void;
  onExamples: () => void;
  onDocs: () => void;
}> = ({ onClose, onStartTutorial, onExamples, onDocs }) => {
  const [tip, setTip] = useState(() => Math.floor(Math.random() * TIPS.length));
  const [hide, setHide] = useState(false);

  const close = () => {
    try {
      localStorage.setItem('retroproc.welcomed', hide ? '1' : '0');
    } catch {
      /* ignore */
    }
    onClose();
  };

  return (
    <Dialog title="Welcome to RetroProc" onClose={close}>
      <div className="p-4 space-y-3 text-[11px]" style={{ width: 420 }}>
        <div>
          <div className="text-[15px] font-bold">Welcome to RetroProc</div>
          <div style={{ color: 'var(--text-muted)' }}>
            A Win95-style 8086 assembler, emulator and IDE — right in your browser.
          </div>
        </div>

        <div className="win32-sunken p-2.5 flex gap-2" style={{ backgroundColor: 'var(--bg-surface)' }}>
          <Lightbulb className="w-4 h-4 shrink-0 mt-0.5" style={{ color: '#c08000' }} />
          <div className="space-y-1.5 flex-1">
            <div className="font-bold">Did you know…</div>
            <p className="m-0 leading-relaxed">{TIPS[tip]}</p>
            <button
              type="button"
              className="win32-btn px-2 py-0.5 text-[10.5px]"
              onClick={() => setTip((t) => (t + 1) % TIPS.length)}
            >
              Next tip
            </button>
          </div>
        </div>

        <div className="grid grid-cols-3 gap-2">
          <button type="button" className="win32-btn px-2 py-1.5 font-bold" onClick={() => { close(); onStartTutorial(); }}>
            Start the tutorial
          </button>
          <button type="button" className="win32-btn px-2 py-1.5" onClick={() => { close(); onExamples(); }}>
            Examples
          </button>
          <button type="button" className="win32-btn px-2 py-1.5" onClick={() => { close(); onDocs(); }}>
            Documentation
          </button>
        </div>

        <div className="flex items-center justify-between pt-1">
          <label className="flex items-center gap-1.5 cursor-pointer select-none">
            <input type="checkbox" checked={hide} onChange={(e) => setHide(e.target.checked)} />
            <span>Don't show this again</span>
          </label>
          <button type="button" className="win32-btn px-5 py-1 font-bold" onClick={close}>
            Close
          </button>
        </div>
      </div>
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Interactive tutorial
// ---------------------------------------------------------------------------

const STEPS: { title: string; body: string }[] = [
  {
    title: 'Write an instruction',
    body:
      'A program is a list of instructions, one on each line. The processor runs them from top to bottom.\n\nType this on the empty line 2:\n\n    mov ax, 5\n\nMOV copies the value on the right into the place on the left. AX is a register: a small 16-bit store inside the processor. "org 100h" says where the program starts, and "ret" ends it.',
  },
  {
    title: 'Compile',
    body:
      'The processor cannot read text. Compiling turns each instruction into bytes: "mov ax, 5" becomes B8 05 00.\n\nPress Compile (the highlighted button, or F7). The strip below the editor shows the size, or what is wrong.',
  },
  {
    title: 'Fix an error',
    body:
      'Line 3 is new and has an error, marked in red while you type. BL is the lower half of BX: it holds one byte, 0 to 255, and 300 does not fit.\n\nChange 300 to 30, then press Next.',
  },
  {
    title: 'Open the emulator',
    body:
      'The emulator is an 8086 made of software. Press Emulate (the highlighted button, or F5). You will see the registers on the left, memory in the middle and your program on the right.\n\nThe yellow line is the next one to run — it has not run yet.',
  },
  {
    title: 'Run one instruction',
    body:
      'Press Single Step (the highlighted button, or F8). Only the yellow line runs.\n\nWatch the registers: AX becomes 0005, and IP goes from 0100 to 0103 — it holds the address of the next instruction, and this one was 3 bytes long.',
  },
  {
    title: 'Read a hexadecimal number',
    body:
      'Press Single Step again. This time "mov bl, 30" runs.\n\nThe L box of BX shows 1E, not 30: the emulator writes numbers in hexadecimal (digits 0–F), and 1E is 1×16 + 14 = 30. The editor shows the same conversion at the end of the line.',
  },
  {
    title: 'Go back',
    body:
      'Press Step Back (the highlighted button). The last instruction is undone: BL is 00 again and IP points back to "mov bl, 30".\n\nA real processor cannot do this. Use it when you miss what an instruction changed.',
  },
  {
    title: 'Stop at a line',
    body:
      'A breakpoint stops the program where you want to look. Click the line number 4 in the gutter: a red dot appears. Then press Emulate (F5).\n\nThe lines above run at full speed, and the program waits before "ret".',
  },
  {
    title: 'Use a device',
    body:
      'A program talks to devices through numbered ports, and OUT sends a value to one. The LED display listens on port 199.\n\nAdd this line above "ret":\n\n    out 199, ax\n\nThen Emulate and Run. The display shows 5, the value of AX.',
  },
  {
    title: 'Write on the screen',
    body:
      'INT calls a built-in service. INT 10h is the screen: AH chooses the service (0Eh prints one character) and AL holds the character.\n\nAdd these lines above "ret":\n\n    mov ah, 0Eh\n    mov al, \'A\'\n    int 10h\n\nEmulate, then Run — the screen shows the letter.',
  },
];

const DONE = {
  title: 'Done!',
  body:
    'You can write, compile, run and debug a program now.\n\nGood next steps:\n• Rest the caret on an instruction to read what it does.\n• Try the programs under Examples in the toolbar.\n• The Documentation window has 15 step-by-step tutorials.',
};

// Code the editor should hold at the start of each step (undefined = leave it alone).
const STEP_CODE: (string | undefined)[] = [
  'org 100h\n\nret\n',
  'org 100h\nmov ax, 5\nret\n',
  'org 100h\nmov ax, 5\nmov bl, 300\nret\n',
  'org 100h\nmov ax, 5\nmov bl, 30\nret\n',
];

// Which toolbar button each step points at (matches data-tour on the buttons).
const STEP_TARGET: (string | null)[] = [null, 'compile', null, 'emulate', 'step', 'step', 'stepback', 'emulate', null, null];
// The view each step needs. Steps 4–6 live in the emulator; the rest in the editor.
const stepView = (s: number): ViewMode => (s >= 4 && s <= 6 ? 'emulator' : 'editor');

export const Tutorial: React.FC<{
  step: number;
  onStep: (n: number) => void;
  onEnd: () => void;
  onSetView: (v: ViewMode) => void;
  onLoadCode: (code: string) => void;
}> = ({ step, onStep, onEnd, onSetView, onLoadCode }) => {
  const last = step >= STEPS.length;
  const content = last ? DONE : STEPS[step];
  const [rect, setRect] = useState<DOMRect | null>(null);

  // Apply the step's view and starter code once when the step changes.
  useEffect(() => {
    onSetView(stepView(step));
    const code = STEP_CODE[step];
    if (code !== undefined) onLoadCode(code);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step]);

  // Track the highlighted button's position (after the view has rendered).
  useLayoutEffect(() => {
    const id = last ? null : STEP_TARGET[step];
    if (!id) {
      setRect(null);
      return;
    }
    let raf = 0;
    const measure = () => {
      const el = document.querySelector(`[data-tour="${id}"]`) as HTMLElement | null;
      setRect(el ? el.getBoundingClientRect() : null);
    };
    raf = requestAnimationFrame(() => requestAnimationFrame(measure));
    window.addEventListener('resize', measure);
    window.addEventListener('scroll', measure, true);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener('resize', measure);
      window.removeEventListener('scroll', measure, true);
    };
  }, [step, last]);

  return (
    <>
      {/* Highlight ring over the target button */}
      {rect && (
        <div
          className="fixed z-[70] pointer-events-none"
          style={{
            left: rect.left - 4,
            top: rect.top - 4,
            width: rect.width + 8,
            height: rect.height + 8,
            border: '2px solid #ff8c00',
            borderRadius: 4,
            boxShadow: '0 0 0 2px rgba(255,140,0,0.35), 0 0 10px rgba(255,140,0,0.6)',
            animation: 'tourPulse 1.1s ease-in-out infinite',
          }}
        />
      )}
      <style>{'@keyframes tourPulse{0%,100%{opacity:1}50%{opacity:0.4}}'}</style>

      {/* Bubble */}
      <div
        className="win32-raised fixed z-[71] shadow-xl flex flex-col"
        style={{ right: 16, bottom: 44, width: 340, backgroundColor: 'var(--bg-panel)' }}
      >
        <div
          className="flex items-center gap-2 px-2 py-1 text-white text-[11px] font-bold"
          style={{ background: 'linear-gradient(90deg,#0a246a,#3a6ea5)' }}
        >
          <GraduationCap className="w-3.5 h-3.5" />
          <span className="flex-1">
            {last ? 'Tutorial' : `Step ${step + 1} of ${STEPS.length}`}
          </span>
          <button type="button" className="hover:bg-white/20 px-1 leading-none" onClick={onEnd} title="End the tutorial">
            ×
          </button>
        </div>
        <div className="p-3 space-y-2 text-[11px]">
          <div className="font-bold text-[12px]">{content.title}</div>
          <p className="m-0 leading-relaxed whitespace-pre-wrap" style={{ color: 'var(--text-main)' }}>
            {content.body}
          </p>
          <div className="flex items-center justify-between pt-1">
            <button
              type="button"
              className="win32-btn px-3 py-1"
              onClick={step === 0 ? onEnd : () => onStep(step - 1)}
            >
              {step === 0 ? 'End' : 'Back'}
            </button>
            {last ? (
              <button type="button" className="win32-btn px-4 py-1 font-bold" onClick={onEnd}>
                Close
              </button>
            ) : (
              <button type="button" className="win32-btn px-4 py-1 font-bold" onClick={() => onStep(step + 1)}>
                {step === STEPS.length - 1 ? 'Finish' : 'Next'}
              </button>
            )}
          </div>
        </div>
      </div>
    </>
  );
};
