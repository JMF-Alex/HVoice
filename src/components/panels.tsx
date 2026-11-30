import { useState } from "react";
import { api, errorText } from "../lib/api";
import type { EffectSlot, Sound } from "../lib/api";
import { EFFECTS, formatGain, formatParam } from "../lib/effects";
import { usePlaying, useStore, useTick } from "../lib/store";
import { Icon } from "./icons";
import { Button, Card, HotkeyInput, IconButton, Meter, Select, Slider, StatusPill, Toggle } from "./ui";

const pct = (g: number) => `${Math.round(g * 100)}%  ·  ${formatGain(g)}`;

/** Live engine status from the tick, compared by value so it only re-renders on change. */
export function useStatus() {
  const { snap } = useStore();
  const json = useTick((t) => JSON.stringify(t?.status ?? snap.status));
  return JSON.parse(json) as typeof snap.status;
}

export function useDeviceChange() {
  const { snap, patchConfig, toast } = useStore();
  return async (patch: { inputDevice?: string | null; outputDevice?: string | null; latencyMs?: number }) => {
    const next = { ...snap.config, ...patch };
    patchConfig(patch);
    try {
      await api.setDevices(next.inputDevice, next.outputDevice, next.latencyMs);
    } catch (e) {
      toast(errorText(e));
    }
  };
}

export function MicPanel() {
  const { snap, patchConfig } = useStore();
  const { config, devices } = snap;
  const status = useStatus();
  const change = useDeviceChange();
  return (
    <Card
      title="Microphone"
      icon="mic"
      actions={<StatusPill status={status.input} idleText="Waiting for output" />}
    >
      <div className="space-y-4">
        <Select
          label="Input device"
          value={config.inputDevice ?? ""}
          onChange={(v) => change({ inputDevice: v || null })}
          options={[
            { value: "", label: "System default microphone" },
            ...devices.inputs.map((d) => ({ value: d.id, label: d.name })),
          ]}
        />
        <div className="flex items-center gap-3">
          <IconButton
            icon={config.micMuted ? "micOff" : "mic"}
            label={config.micMuted ? "Unmute microphone" : "Mute microphone"}
            active={config.micMuted}
            onClick={() => {
              patchConfig({ micMuted: !config.micMuted });
              void api.setMuted("mic", !config.micMuted);
            }}
          />
          <div className="flex-1">
            <Meter source="inputPeak" muted={config.micMuted} label="Microphone level" />
          </div>
        </div>
        <Slider
          label="Input gain"
          value={config.micGain}
          min={0}
          max={2}
          step={0.01}
          format={pct}
          onChange={(v) => {
            patchConfig({ micGain: v });
            void api.setGain("mic", v);
          }}
        />
        {status.input.state === "failed" && <p className="text-xs text-danger">{status.input.error}</p>}
      </div>
    </Card>
  );
}

const isCable = (name: string) => name.includes("CABLE Input");

export function OutputPanel() {
  const { snap, patchConfig } = useStore();
  const { config, devices } = snap;
  const status = useStatus();
  const change = useDeviceChange();
  const hasCable = devices.outputs.some((d) => isCable(d.name));
  const selected = devices.outputs.find((d) => d.id === config.outputDevice);
  return (
    <Card title="Virtual microphone" icon="speaker" actions={<StatusPill status={status.output} />}>
      <div className="space-y-4">
        <Select
          label="Send mix to"
          value={config.outputDevice ?? ""}
          onChange={(v) => change({ outputDevice: v || null })}
          options={[
            { value: "", label: "None (engine stopped)" },
            ...devices.outputs.map((d) => ({
              value: d.id,
              label: isCable(d.name) ? `${d.name}  —  virtual mic` : d.name,
            })),
          ]}
        />
        <Meter source="outputPeak" label="Output level" />
        <Slider
          label="Master volume"
          value={config.masterGain}
          min={0}
          max={2}
          step={0.01}
          format={pct}
          onChange={(v) => {
            patchConfig({ masterGain: v });
            void api.setGain("master", v);
          }}
        />
        {!hasCable && (
          <p className="rounded-lg border border-warn/30 bg-warn/5 p-3 text-xs leading-relaxed text-warn">
            VB-CABLE was not found. Install it from vb-audio.com/Cable, then restart Voice Studio. Discord
            and other apps will see the mix as the microphone “CABLE Output”.
          </p>
        )}
        {selected && isCable(selected.name) && (
          <p className="text-xs text-muted">
            In Discord, choose <span className="text-fg">CABLE Output</span> as your input device.
          </p>
        )}
        {selected && !isCable(selected.name) && (
          <p className="text-xs text-muted">
            This is a regular playback device: you will hear the mix, but other apps can’t use it as a mic.
          </p>
        )}
        {status.output.state === "failed" && <p className="text-xs text-danger">{status.output.error}</p>}
      </div>
    </Card>
  );
}

export function SoundsVolume() {
  const { snap, patchConfig } = useStore();
  const { soundsGain, soundsMuted } = snap.config;
  return (
    <div className="flex items-end gap-3">
      <IconButton
        icon="speaker"
        label={soundsMuted ? "Unmute sounds" : "Mute sounds"}
        active={soundsMuted}
        onClick={() => {
          patchConfig({ soundsMuted: !soundsMuted });
          void api.setMuted("sounds", !soundsMuted);
        }}
      />
      <div className="flex-1">
        <Slider
          label={soundsMuted ? "Sounds volume (muted)" : "Sounds volume"}
          value={soundsGain}
          min={0}
          max={2}
          step={0.01}
          format={pct}
          onChange={(v) => {
            patchConfig({ soundsGain: v });
            void api.setGain("sounds", v);
          }}
        />
      </div>
    </div>
  );
}

export function PresetPicker({ compact }: { compact?: boolean }) {
  const { snap, setSnap, toast } = useStore();
  const { config, builtinPresets } = snap;
  const presets = [...builtinPresets, ...config.presets];
  const apply = async (name: string) => {
    try {
      const effects = await api.applyPreset(name);
      setSnap((s) => ({ ...s, config: { ...s.config, effects, activePreset: name } }));
    } catch (e) {
      toast(errorText(e));
    }
  };
  const off = async () => {
    // "Off" disables every slot but keeps each effect's tuning.
    const effects = config.effects.map((s) => ({ ...s, enabled: false }));
    setSnap((s) => ({ ...s, config: { ...s.config, effects, activePreset: null } }));
    await Promise.all(effects.map((slot, i) => api.setEffect(i, slot))).catch((e) => toast(errorText(e)));
  };
  const anyOn = config.effects.some((e) => e.enabled);
  const chip = (active: boolean) =>
    `rounded-lg border px-3 ${compact ? "py-2" : "py-2.5"} text-[13px] font-medium transition-colors ${
      active ? "border-accent bg-accent-soft text-fg" : "border-line bg-raised text-muted hover:text-fg"
    }`;
  return (
    <div className={`grid gap-2 ${compact ? "grid-cols-4" : "grid-cols-[repeat(auto-fill,minmax(130px,1fr))]"}`}>
      <button className={chip(!anyOn)} onClick={off}>
        No effects
      </button>
      {presets.map((p) => (
        <button key={p.name} className={chip(config.activePreset === p.name && anyOn)} onClick={() => apply(p.name)}>
          {p.name}
        </button>
      ))}
    </div>
  );
}

export function EffectCard({ index, slot }: { index: number; slot: EffectSlot }) {
  const { setSnap, toast } = useStore();
  const spec = EFFECTS[slot.config.type];
  const update = (next: EffectSlot) => {
    setSnap((s) => {
      const effects = s.config.effects.slice();
      effects[index] = next;
      return { ...s, config: { ...s.config, effects, activePreset: null } };
    });
    api.setEffect(index, next).catch((e) => toast(errorText(e)));
  };
  return (
    <div className={`rounded-xl border p-4 transition-colors ${slot.enabled ? "border-accent/40 bg-surface" : "border-line bg-surface/60"}`}>
      <div className="mb-3 flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <h3 className="text-sm font-semibold">{spec.label}</h3>
          <p className="truncate text-xs text-muted">{spec.description}</p>
        </div>
        <Toggle label={`Enable ${spec.label}`} checked={slot.enabled} onChange={(enabled) => update({ ...slot, enabled })} />
      </div>
      <div className={`space-y-3 ${slot.enabled ? "" : "opacity-50"}`}>
        {spec.params.map((p) => (
          <Slider
            key={p.key}
            label={p.label}
            value={Number(slot.config[p.key])}
            min={p.min}
            max={p.max}
            step={p.step}
            format={(v) => formatParam(p, v)}
            onChange={(v) => update({ ...slot, config: { ...slot.config, [p.key]: v } })}
          />
        ))}
      </div>
    </div>
  );
}

export function SoundPad({ sound, onEdit }: { sound: Sound; onEdit?: () => void }) {
  const { toast } = useStore();
  const playing = usePlaying().has(sound.id);
  return (
    <div
      className={`group relative flex h-24 flex-col justify-between rounded-xl border p-3 transition-colors ${
        playing ? "border-accent bg-accent-soft" : "border-line bg-raised hover:border-accent/50"
      }`}
    >
      <button
        className="absolute inset-0 rounded-xl"
        aria-label={`${playing ? "Stop" : "Play"} ${sound.name}`}
        onClick={() =>
          (playing && sound.mode !== "overlap" ? api.stopSound(sound.id) : api.playSound(sound.id)).catch((e) =>
            toast(errorText(e)),
          )
        }
      />
      <div className="pointer-events-none flex items-start gap-2">
        <span className="line-clamp-2 flex-1 text-[13px] leading-tight font-medium">{sound.name}</span>
        <Icon name={playing ? "stop" : "play"} size={12} className={playing ? "text-accent" : "text-muted"} />
      </div>
      <div className="pointer-events-none flex items-center gap-1.5 text-[11px] text-muted">
        {sound.looped && <Icon name="repeat" size={11} />}
        {sound.hotkey && <span className="rounded bg-bg/60 px-1.5 py-0.5">{sound.hotkey.replace(/Key|Digit/g, "").replace("Control", "Ctrl")}</span>}
        {playing && (
          <span className="ml-auto flex h-3 items-end gap-0.5" aria-hidden="true">
            {[0, 1, 2].map((i) => (
              <span key={i} className="w-0.5 animate-pulse rounded-full bg-accent" style={{ height: `${6 + i * 3}px`, animationDelay: `${i * 150}ms` }} />
            ))}
          </span>
        )}
      </div>
      {onEdit && (
        <button
          onClick={onEdit}
          aria-label={`Edit ${sound.name}`}
          className="absolute right-2 bottom-2 hidden rounded-md p-1 text-muted group-hover:block hover:bg-bg/60 hover:text-fg focus-visible:block"
        >
          <Icon name="pencil" size={13} />
        </button>
      )}
    </div>
  );
}

export function SoundEditor({ sound, categories, onClose }: { sound: Sound; categories: string[]; onClose: () => void }) {
  const { setSnap, toast } = useStore();
  const [draft, setDraft] = useState(sound);
  const save = async (next: Sound) => {
    setDraft(next);
    try {
      await api.updateSound(next);
      setSnap((s) => ({ ...s, config: { ...s.config, sounds: s.config.sounds.map((x) => (x.id === next.id ? next : x)) } }));
    } catch (e) {
      toast(errorText(e));
      setDraft((d) => ({ ...d, hotkey: sound.hotkey }));
    }
  };
  const remove = async () => {
    try {
      await api.deleteSound(sound.id);
      setSnap((s) => ({ ...s, config: { ...s.config, sounds: s.config.sounds.filter((x) => x.id !== sound.id) } }));
      onClose();
    } catch (e) {
      toast(errorText(e));
    }
  };
  return (
    <Card title="Edit sound" icon="pencil" actions={<IconButton icon="x" label="Close editor" onClick={onClose} />}>
      <div className="space-y-4">
        <label className="block">
          <span className="mb-1 block text-xs text-muted">Name</span>
          <input
            type="text"
            value={draft.name}
            onChange={(e) => setDraft({ ...draft, name: e.target.value })}
            onBlur={() => draft.name.trim() && void save({ ...draft, name: draft.name.trim() })}
            className="h-9 w-full rounded-lg border border-line bg-raised px-3 text-[13px] outline-none focus:border-accent"
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-xs text-muted">Category</span>
          <input
            type="text"
            list="sound-categories"
            value={draft.category}
            onChange={(e) => setDraft({ ...draft, category: e.target.value })}
            onBlur={() => void save({ ...draft, category: draft.category.trim() || "General" })}
            className="h-9 w-full rounded-lg border border-line bg-raised px-3 text-[13px] outline-none focus:border-accent"
          />
          <datalist id="sound-categories">
            {categories.map((c) => (
              <option key={c} value={c} />
            ))}
          </datalist>
        </label>
        <Slider label="Volume" value={draft.gain} min={0} max={2} step={0.01} format={pct} onChange={(gain) => void save({ ...draft, gain })} />
        <Select
          label="When triggered while playing"
          value={draft.mode}
          onChange={(v) => void save({ ...draft, mode: v as Sound["mode"] })}
          options={[
            { value: "restart", label: "Restart from the beginning" },
            { value: "toggle", label: "Stop it (toggle)" },
            { value: "overlap", label: "Play another copy on top" },
          ]}
        />
        <div className="flex items-center justify-between">
          <span className="text-[13px]">Loop</span>
          <Toggle label="Loop" checked={draft.looped} onChange={(looped) => void save({ ...draft, looped })} />
        </div>
        <div>
          <span className="mb-1 block text-xs text-muted">Global shortcut</span>
          <HotkeyInput value={draft.hotkey} onChange={(hotkey) => void save({ ...draft, hotkey })} />
        </div>
        <Button variant="danger" icon="trash" onClick={remove}>
          Delete sound
        </Button>
      </div>
    </Card>
  );
}
