import { useState } from "react";
import { EffectCard, PresetPicker } from "../components/panels";
import { Button, Card } from "../components/ui";
import { api, errorText } from "../lib/api";
import { useStore } from "../lib/store";

export function Effects() {
  const { snap, setSnap, toast } = useStore();
  const { effects, presets, activePreset } = snap.config;
  const [name, setName] = useState("");
  const custom = presets.find((p) => p.name === activePreset);

  const save = async () => {
    const n = name.trim();
    if (!n) return;
    try {
      const presets = await api.savePreset(n);
      setSnap((s) => ({ ...s, config: { ...s.config, presets, activePreset: n } }));
      setName("");
      toast(`Saved preset “${n}”`, "info");
    } catch (e) {
      toast(errorText(e));
    }
  };

  const remove = async (n: string) => {
    try {
      const presets = await api.deletePreset(n);
      setSnap((s) => ({ ...s, config: { ...s.config, presets, activePreset: null } }));
    } catch (e) {
      toast(errorText(e));
    }
  };

  return (
    <div className="space-y-5">
      <Card
        title="Presets"
        icon="wand"
        actions={
          custom && (
            <Button variant="danger" icon="trash" onClick={() => remove(custom.name)}>
              Delete “{custom.name}”
            </Button>
          )
        }
      >
        <PresetPicker />
        <form
          className="mt-4 flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Save current settings as a preset…"
            aria-label="Preset name"
            maxLength={40}
            className="h-8 flex-1 rounded-lg border border-line bg-raised px-3 text-[13px] outline-none focus:border-accent"
          />
          <Button icon="save" type="submit" disabled={!name.trim()}>
            Save preset
          </Button>
        </form>
      </Card>
      <p className="text-xs text-muted">Effects run top to bottom on your microphone. Soundboard audio is not affected.</p>
      <div className="grid gap-4 md:grid-cols-2 2xl:grid-cols-3">
        {effects.map((slot, i) => (
          <EffectCard key={slot.config.type} index={i} slot={slot} />
        ))}
      </div>
    </div>
  );
}
