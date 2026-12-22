import React, { useRef, useState, useSyncExternalStore } from 'react';
import {
  Bot,
  Cpu,
  Gauge,
  Hash,
  Monitor,
  Printer,
  Thermometer as ThermometerIcon,
  TrafficCone,
} from 'lucide-react';
import type { VirtualDeviceId } from '../core/types';
import { DEVICE_METADATA, type DeviceManager } from './deviceModels';
import { LedDisplay } from './LedDisplay';
import { TrafficLights } from './TrafficLights';
import { StepperMotor } from './StepperMotor';
import { Thermometer } from './Thermometer';
import { RobotDevice } from './RobotDevice';
import { PrinterDevice } from './PrinterDevice';
import { SimpleIo } from './SimpleIo';
import { VgaState } from './VgaState';

export interface DeviceWindowProps {
  deviceId: VirtualDeviceId;
  manager: DeviceManager;
  onClose?: () => void;
  floating?: boolean;
  defaultPosition?: { x: number; y: number };
  className?: string;
}

const DEVICE_ICONS: Record<VirtualDeviceId, React.ComponentType<{ className?: string }>> = {
  led_display: Hash,
  traffic_lights: TrafficCone,
  stepper_motor: Gauge,
  thermometer: ThermometerIcon,
  robot: Bot,
  printer: Printer,
  simple: Cpu,
  vga_state: Monitor,
};

export const DeviceWindow: React.FC<DeviceWindowProps> = ({
  deviceId,
  manager,
  onClose,
  floating = false,
  defaultPosition = { x: 24, y: 24 },
  className = '',
}) => {
  // Re-render whenever DeviceManager ticks or mutates state
  useSyncExternalStore(
    (cb) => manager.subscribe(cb),
    () => manager.version,
  );

  const [pos, setPos] = useState(defaultPosition);
  const dragRef = useRef<{ startX: number; startY: number; origX: number; origY: number } | null>(null);

  const meta = DEVICE_METADATA[deviceId];
  const Icon = DEVICE_ICONS[deviceId];
  const onMutate = () => manager.notify();

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!floating) return;
    if ((e.target as HTMLElement).closest('button')) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      startX: e.clientX,
      startY: e.clientY,
      origX: pos.x,
      origY: pos.y,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!floating || !dragRef.current) return;
    setPos({
      x: dragRef.current.origX + (e.clientX - dragRef.current.startX),
      y: dragRef.current.origY + (e.clientY - dragRef.current.startY),
    });
  };

  const handlePointerUp = () => {
    dragRef.current = null;
  };

  const renderBody = () => {
    switch (deviceId) {
      case 'led_display':
        return <LedDisplay model={manager.ledDisplay} />;
      case 'traffic_lights':
        return <TrafficLights model={manager.trafficLights} />;
      case 'stepper_motor':
        return <StepperMotor model={manager.stepperMotor} />;
      case 'thermometer':
        return <Thermometer model={manager.thermometer} onMutate={onMutate} />;
      case 'robot':
        return <RobotDevice model={manager.robot} onMutate={onMutate} />;
      case 'printer':
        return <PrinterDevice model={manager.printer} onMutate={onMutate} />;
      case 'simple':
        return <SimpleIo model={manager.simple} onMutate={onMutate} />;
      case 'vga_state':
        return <VgaState model={manager.vgaState} onMutate={onMutate} />;
    }
  };

  return (
    <section
      style={{
        ...(floating ? { position: 'fixed', left: pos.x, top: pos.y, zIndex: 50 } : {}),
        backgroundColor: 'var(--bg-panel)',
        color: 'var(--text-main)',
      }}
      className={`win32-raised shadow-xl overflow-hidden flex flex-col w-full max-w-[340px] ${className}`}
      aria-label={meta.title}
    >
      {/* Classic Win32 Title Bar */}
      <header
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        className={`win32-titlebar flex items-center justify-between gap-2 px-1.5 py-[3px] ${
          floating ? 'cursor-move' : ''
        }`}
      >
        <div className="flex items-center gap-1.5 min-w-0">
          <Icon className="w-3.5 h-3.5 text-white shrink-0" />
          <span className="text-[11px] font-bold truncate">{meta.title}</span>
          <span className="text-[10px] font-mono opacity-80 truncate">{meta.portsLabel}</span>
        </div>

        {onClose && (
          <button type="button" onClick={onClose} aria-label={`Close ${meta.title}`} className="win32-winbtn shrink-0">
            ×
          </button>
        )}
      </header>

      {/* Device Body */}
      <div className="p-2">{renderBody()}</div>
    </section>
  );
};
