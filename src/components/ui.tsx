import { useEffect, useRef, useState } from "react";
import type { ButtonHTMLAttributes, ReactNode } from "react";
import { Icon } from "./icons";
import type { IconName } from "./icons";
import { gainToDb } from "../lib/effects";
import { onTick } from "../lib/store";
import type { StreamStatus } from "../lib/api";

export function Card({ title, icon, actions, children, className = "" }: {
  title?: string;
  icon?: IconName;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={`rounded-xl border border-line bg-surface p-5 shadow-[0_1px_0_#ffffff08_inset] ${className}`}>
      {title && (
        <header className="mb-4 flex items-center gap-2">
          {icon && <Icon name={icon} className="text-accent" />}
          <h2 className="text-[13px] font-semibold tracking-wide text-fg uppercase">{title}</h2>
          <div className="ml-auto flex items-center gap-2">{actions}</div>
        </header>
      )}
      {children}
    </section>
  );
}

type Variant = "primary" | "ghost" | "danger";

export function Button({ variant = "ghost", icon, children, className = "", ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: Variant;
  icon?: IconName;
}) {
  const styles: Record<Variant, string> = {
    primary: "bg-accent-strong text-white hover:bg-accent",
    ghost: "border border-line bg-raised text-fg hover:border-accent/50",
    danger: "border border-danger/30 bg-transparent text-danger hover:bg-danger/10",
  };
  return (
    <button
      className={`inline-flex h-8 items-center gap-1.5 rounded-lg px-3 text-[13px] font-medium transition-colors disabled:opacity-40 ${styles[variant]} ${className}`}
      {...rest}
    >
      {icon && <Icon name={icon} size={14} />}
      {children}
    </button>
  );
}

export function IconButton({ icon, label, active, className = "", ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & {
  icon: IconName;
  label: string;
  active?: boolean;
}) {
  return (
    <button
      aria-label={label}
      title={label}
      className={`inline-flex h-8 w-8 items-center justify-center rounded-lg border transition-colors ${
        active ? "border-accent/60 bg-accent-soft text-accent" : "border-line bg-raised text-muted hover:text-fg"
      } ${className}`}
      {...rest}
    >
      <Icon name={icon} size={15} />
    </button>
  );
}

export function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${checked ? "bg-accent-strong" : "bg-line"}`}
    >
      <span
        className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-white transition-transform ${checked ? "translate-x-4" : ""}`}
      />
    </button>
  );
}

export function Slider({ label, value, min, max, step, format, onChange, disabled }: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  format: (v: number) => string;
  onChange: (v: number) => void;
  disabled?: boolean;
}) {
  const fill = `${((value - min) / (max - min)) * 100}%`;
  return (
    <label className="block">
      <div className="mb-1 flex justify-between text-xs">
        <span className="text-muted">{label}</span>
        <span className="font-medium text-fg tabular-nums">{format(value)}</span>
      </div>
      <input
        type="range"
        className="slider"
        style={{ "--fill": fill } as React.CSSProperties}
        min={min}
        max={max}
        step={step}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(Number(e.target.value))}
      />
    </label>
  );
}

export function Select({ value, onChange, options, label }: {
  value: string;
  onChange: (v: string) => void;
  options: { value: string; label: string }[];
  label: string;
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-xs text-muted">{label}</span>
      <select
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="h-9 w-full rounded-lg border border-line bg-raised px-3 text-[13px] text-fg outline-none hover:border-accent/50"
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </label>
  );
}

const METER_FLOOR_DB = -60;

/**
 * Horizontal peak meter, -60..0 dBFS, with smooth fall-off. Updates the DOM directly on each
 * engine tick instead of re-rendering React 30 times a second.
 */
export function Meter({ source, muted, label }: { source: "inputPeak" | "outputPeak"; muted?: boolean; label: string }) {
  const bar = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let level = 0;
    return onTick((t) => {
      // Instant attack, ~2 dB per tick release.
      level = Math.max(t[source], level * 0.8);
      const db = gainToDb(level);
      const pct = Math.max(0, Math.min(1, (db - METER_FLOOR_DB) / -METER_FLOOR_DB)) * 100;
      const el = bar.current;
      if (!el) return;
      el.style.width = `${pct}%`;
      el.dataset.zone = db > -3 ? "hot" : db > -12 ? "warm" : "ok";
      el.parentElement?.setAttribute("aria-valuenow", String(Math.round(Math.max(db, METER_FLOOR_DB))));
    });
  }, [source]);
  return (
    <div
      className="relative h-2 w-full overflow-hidden rounded-full bg-line"
      role="meter"
      aria-valuemin={METER_FLOOR_DB}
      aria-valuemax={0}
      aria-valuenow={METER_FLOOR_DB}
      aria-label={label}
    >
      <div
        ref={bar}
        data-zone="ok"
        className={`h-full w-0 rounded-full ${
          muted ? "bg-muted/40" : "bg-ok data-[zone=hot]:bg-danger data-[zone=warm]:bg-warn"
        }`}
        style={{ transition: "width 60ms linear" }}
      />
      {/* -12 and -3 dB marks */}
      <div className="absolute inset-y-0 left-[80%] w-px bg-bg/60" />
      <div className="absolute inset-y-0 left-[95%] w-px bg-bg/60" />
    </div>
  );
}

export function StatusPill({ status, idleText = "Not selected" }: { status: StreamStatus; idleText?: string }) {
  const map = {
    running: { dot: "bg-ok", text: "Connected" },
    idle: { dot: "bg-muted", text: idleText },
    failed: { dot: "bg-danger", text: "Disconnected" },
  } as const;
  const s = map[status.state];
  return (
    <span
      className="inline-flex items-center gap-1.5 rounded-full border border-line bg-raised px-2 py-0.5 text-[11px] text-muted"
      title={status.error ?? status.device ?? undefined}
    >
      <span className={`h-1.5 w-1.5 rounded-full ${s.dot}`} />
      {s.text}
    </span>
  );
}

const MODIFIERS = ["Control", "Shift", "Alt", "Meta"];

/** Records a global shortcut as "Control+Shift+KeyA" (layout-independent key codes). */
export function HotkeyInput({ value, onChange }: { value: string | null; onChange: (v: string | null) => void }) {
  const [recording, setRecording] = useState(false);
  const pretty = (v: string) =>
    v
      .split("+")
      .map((p) => p.replace(/^Key/, "").replace(/^Digit/, "").replace("Control", "Ctrl").replace("Super", "Win"))
      .join(" + ");
  return (
    <button
      type="button"
      onClick={() => setRecording(true)}
      onBlur={() => setRecording(false)}
      onKeyDown={(e) => {
        if (!recording) return;
        e.preventDefault();
        if (e.key === "Escape") return setRecording(false);
        if (e.key === "Backspace" || e.key === "Delete") {
          onChange(null);
          return setRecording(false);
        }
        if (MODIFIERS.includes(e.key)) return;
        const mods = [e.ctrlKey && "Control", e.shiftKey && "Shift", e.altKey && "Alt", e.metaKey && "Super"].filter(Boolean);
        // Bare letters would hijack typing everywhere; F-keys and numpad are fine alone.
        const safeAlone = /^(F\d+|Numpad.*)$/.test(e.code);
        if (mods.length === 0 && !safeAlone) return;
        onChange([...mods, e.code].join("+"));
        setRecording(false);
      }}
      className={`flex h-9 w-full items-center gap-2 rounded-lg border px-3 text-left text-[13px] ${
        recording ? "border-accent bg-accent-soft text-fg" : "border-line bg-raised text-muted hover:border-accent/50"
      }`}
    >
      <Icon name="keyboard" size={14} />
      {recording ? "Press a key combination… (Esc cancel, Del clear)" : value ? <span className="text-fg">{pretty(value)}</span> : "No shortcut"}
    </button>
  );
}
