import React, { useRef, useState } from 'react';

export interface FloatingWindowProps {
  title: string;
  icon?: React.ReactNode;
  z: number;
  focused: boolean;
  onFocus: () => void;
  onClose: () => void;
  defaultPos: { x: number; y: number };
  width?: number;
  height?: number;
  /** When true the body scrolls; otherwise it sizes to content. */
  scroll?: boolean;
  children: React.ReactNode;
}

/**
 * A draggable, closable Win95-style window that floats over the desktop.
 * Drag by the title bar, click anywhere to bring it to the front.
 */
export const FloatingWindow: React.FC<FloatingWindowProps> = ({
  title,
  icon,
  z,
  focused,
  onFocus,
  onClose,
  defaultPos,
  width,
  height,
  scroll = true,
  children,
}) => {
  const [pos, setPos] = useState(defaultPos);
  const [maximized, setMaximized] = useState(false);
  const drag = useRef<{ dx: number; dy: number } | null>(null);

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if ((e.target as HTMLElement).closest('button')) return;
    onFocus();
    if (maximized) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { dx: e.clientX - pos.x, dy: e.clientY - pos.y };
  };
  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    setPos({
      x: Math.max(-40, e.clientX - drag.current.dx),
      y: Math.max(0, e.clientY - drag.current.dy),
    });
  };
  const onPointerUp = () => {
    drag.current = null;
  };

  const frameStyle: React.CSSProperties = maximized
    ? { position: 'absolute', inset: 0, zIndex: z }
    : { position: 'absolute', left: pos.x, top: pos.y, width, zIndex: z };

  return (
    <div
      className="win32-raised flex flex-col shadow-lg"
      style={{ ...frameStyle, backgroundColor: 'var(--bg-panel)', maxWidth: maximized ? undefined : '96vw' }}
      onMouseDown={onFocus}
    >
      {/* Title bar */}
      <div
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onDoubleClick={() => setMaximized((m) => !m)}
        className={`flex items-center justify-between gap-2 px-1 py-[2px] select-none ${
          maximized ? '' : 'cursor-move'
        } ${focused ? 'win32-titlebar' : 'win32-titlebar-inactive'}`}
      >
        <div className="flex items-center gap-1.5 min-w-0 px-1">
          {icon}
          <span className="truncate text-[11px] font-bold" style={{ color: focused ? '#fff' : '#e4e4e4' }}>
            {title}
          </span>
        </div>
        <div className="flex items-center gap-[2px]">
          <button type="button" className="win32-winbtn" title="Maximize" onClick={() => setMaximized((m) => !m)}>
            {maximized ? '🗗' : '□'}
          </button>
          <button type="button" className="win32-winbtn" title="Close" onClick={onClose}>
            ×
          </button>
        </div>
      </div>

      {/* Body */}
      <div
        className={`${maximized ? 'flex-1 min-h-0' : ''} ${scroll ? 'overflow-auto' : 'overflow-hidden'}`}
        style={{ height: maximized ? undefined : height }}
      >
        {children}
      </div>
    </div>
  );
};

/**
 * Positions a child that already draws its own Win95 title bar, and drags it by
 * that title bar. Used for panels (screen, inspectors) that are windows already.
 */
export const DraggablePane: React.FC<{
  z: number;
  onFocus: () => void;
  defaultPos: { x: number; y: number };
  width?: number;
  children: React.ReactNode;
}> = ({ z, onFocus, defaultPos, width, children }) => {
  const [pos, setPos] = useState(defaultPos);
  const drag = useRef<{ dx: number; dy: number } | null>(null);
  const down = (e: React.PointerEvent<HTMLDivElement>) => {
    const t = e.target as HTMLElement;
    if (!t.closest('.win32-titlebar') || t.closest('button')) return;
    onFocus();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { dx: e.clientX - pos.x, dy: e.clientY - pos.y };
  };
  const move = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    setPos({ x: Math.max(-40, e.clientX - drag.current.dx), y: Math.max(0, e.clientY - drag.current.dy) });
  };
  const up = () => {
    drag.current = null;
  };
  return (
    <div
      style={{ position: 'absolute', left: pos.x, top: pos.y, width, zIndex: z }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onMouseDown={onFocus}
    >
      {children}
    </div>
  );
};
