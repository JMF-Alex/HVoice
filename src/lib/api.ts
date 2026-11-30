// Typed wrappers over the Tauri commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";

export type EffectType =
  | "noiseGate"
  | "compressor"
  | "equalizer"
  | "pitchShift"
  | "robot"
  | "distortion"
  | "chorus"
  | "echo"
  | "reverb";

export type EffectConfig = { type: EffectType } & Record<string, number | string>;

export interface EffectSlot {
  enabled: boolean;
  config: EffectConfig;
}

export interface Preset {
  name: string;
  effects: EffectSlot[];
}

export type PlayMode = "overlap" | "restart" | "toggle";

export interface Sound {
  id: number;
  name: string;
  file: string;
  category: string;
  gain: number;
  looped: boolean;
  mode: PlayMode;
  hotkey: string | null;
}

export interface AppConfig {
  inputDevice: string | null;
  outputDevice: string | null;
  latencyMs: number;
  micGain: number;
  micMuted: boolean;
  soundsGain: number;
  soundsMuted: boolean;
  masterGain: number;
  effects: EffectSlot[];
  activePreset: string | null;
  presets: Preset[];
  sounds: Sound[];
  stopAllHotkey: string | null;
  minimizeToTray: boolean;
}

export interface Device {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface Devices {
  inputs: Device[];
  outputs: Device[];
}

export interface StreamStatus {
  state: "idle" | "running" | "failed";
  device: string | null;
  error: string | null;
}

export interface EngineStatus {
  input: StreamStatus;
  output: StreamStatus;
  sampleRate: number;
  underruns: number;
  overruns: number;
}

export interface Snapshot {
  config: AppConfig;
  builtinPresets: Preset[];
  devices: Devices;
  status: EngineStatus;
  autostart: boolean;
}

export interface Tick {
  inputPeak: number;
  outputPeak: number;
  playing: number[];
  status: EngineStatus;
}

export type Channel = "mic" | "sounds" | "master";

export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  refreshDevices: () => invoke<Devices>("refresh_devices"),
  setDevices: (input: string | null, output: string | null, latencyMs: number) =>
    invoke<EngineStatus>("set_devices", { input, output, latencyMs }),
  setGain: (channel: Channel, gain: number) => invoke<void>("set_gain", { channel, gain }),
  setMuted: (channel: Channel, muted: boolean) => invoke<void>("set_muted", { channel, muted }),
  setEffect: (index: number, slot: EffectSlot) => invoke<void>("set_effect", { index, slot }),
  applyPreset: (name: string) => invoke<EffectSlot[]>("apply_preset", { name }),
  savePreset: (name: string) => invoke<Preset[]>("save_preset", { name }),
  deletePreset: (name: string) => invoke<Preset[]>("delete_preset", { name }),
  importSounds: () => invoke<{ sounds: Sound[]; errors: string[] }>("import_sounds"),
  updateSound: (sound: Sound) => invoke<void>("update_sound", { sound }),
  deleteSound: (id: number) => invoke<void>("delete_sound", { id }),
  playSound: (id: number) => invoke<void>("play_sound", { id }),
  stopSound: (id: number) => invoke<void>("stop_sound", { id }),
  stopAll: () => invoke<void>("stop_all"),
  setStopAllHotkey: (hotkey: string | null) => invoke<void>("set_stop_all_hotkey", { hotkey }),
  setAppSettings: (minimizeToTray: boolean, autostart: boolean) =>
    invoke<void>("set_app_settings", { minimizeToTray, autostart }),
  restartEngine: () => invoke<EngineStatus>("restart_engine"),
};

export const errorText = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
