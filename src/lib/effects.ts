import type { EffectType } from "./api";

export interface ParamSpec {
  key: string;
  label: string;
  min: number;
  max: number;
  step: number;
  unit?: string;
  /** Display as percent of a 0..1 value. */
  percent?: boolean;
}

export interface EffectSpec {
  label: string;
  description: string;
  params: ParamSpec[];
}

const mix: ParamSpec = { key: "mix", label: "Mix", min: 0, max: 1, step: 0.01, percent: true };

// Ranges match the clamps in crates/audio-engine/src/effects.
export const EFFECTS: Record<EffectType, EffectSpec> = {
  noiseGate: {
    label: "Noise Gate",
    description: "Silences the mic between words",
    params: [
      { key: "thresholdDb", label: "Threshold", min: -90, max: 0, step: 1, unit: "dB" },
      { key: "attackMs", label: "Attack", min: 0.1, max: 50, step: 0.1, unit: "ms" },
      { key: "releaseMs", label: "Release", min: 5, max: 2000, step: 5, unit: "ms" },
    ],
  },
  pitchShift: {
    label: "Pitch Shift",
    description: "Raise or lower your voice",
    params: [{ key: "semitones", label: "Semitones", min: -12, max: 12, step: 0.5, unit: "st" }],
  },
  robot: {
    label: "Robot",
    description: "Ring modulation with metallic resonance",
    params: [{ key: "frequencyHz", label: "Frequency", min: 10, max: 500, step: 1, unit: "Hz" }, mix],
  },
  distortion: {
    label: "Distortion",
    description: "Saturated, overdriven voice",
    params: [{ key: "driveDb", label: "Drive", min: 0, max: 40, step: 0.5, unit: "dB" }, mix],
  },
  equalizer: {
    label: "Equalizer",
    description: "Low, mid and high tone controls",
    params: [
      { key: "lowDb", label: "Low", min: -18, max: 18, step: 0.5, unit: "dB" },
      { key: "midDb", label: "Mid", min: -18, max: 18, step: 0.5, unit: "dB" },
      { key: "highDb", label: "High", min: -18, max: 18, step: 0.5, unit: "dB" },
    ],
  },
  compressor: {
    label: "Compressor",
    description: "Evens out loud and quiet speech",
    params: [
      { key: "thresholdDb", label: "Threshold", min: -60, max: 0, step: 1, unit: "dB" },
      { key: "ratio", label: "Ratio", min: 1, max: 20, step: 0.1, unit: ":1" },
      { key: "attackMs", label: "Attack", min: 0.1, max: 200, step: 0.1, unit: "ms" },
      { key: "releaseMs", label: "Release", min: 5, max: 2000, step: 5, unit: "ms" },
      { key: "makeupDb", label: "Makeup", min: 0, max: 24, step: 0.5, unit: "dB" },
    ],
  },
  chorus: {
    label: "Chorus",
    description: "Thick, doubled voice",
    params: [
      { key: "rateHz", label: "Rate", min: 0.05, max: 8, step: 0.05, unit: "Hz" },
      { key: "depthMs", label: "Depth", min: 0, max: 10, step: 0.1, unit: "ms" },
      mix,
    ],
  },
  echo: {
    label: "Echo",
    description: "Repeating delay",
    params: [
      { key: "delayMs", label: "Delay", min: 10, max: 2000, step: 5, unit: "ms" },
      { key: "feedback", label: "Feedback", min: 0, max: 0.95, step: 0.01, percent: true },
      mix,
    ],
  },
  reverb: {
    label: "Reverb",
    description: "Room ambience",
    params: [
      { key: "roomSize", label: "Room size", min: 0, max: 1, step: 0.01, percent: true },
      { key: "damping", label: "Damping", min: 0, max: 1, step: 0.01, percent: true },
      mix,
    ],
  },
};

export function formatParam(p: ParamSpec, v: number) {
  if (p.percent) return `${Math.round(v * 100)}%`;
  const digits = p.step < 1 ? 1 : 0;
  return `${v.toFixed(digits)}${p.unit ? (p.unit.startsWith(":") ? "" : " ") + p.unit : ""}`;
}

export const gainToDb = (g: number) => (g <= 0.00001 ? -Infinity : 20 * Math.log10(g));

export const formatGain = (g: number) => {
  const db = gainToDb(g);
  return db === -Infinity ? "−∞ dB" : `${db >= 0 ? "+" : ""}${db.toFixed(1)} dB`;
};
