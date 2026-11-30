import { useState } from "react";
import { SoundEditor, SoundPad, SoundsVolume } from "../components/panels";
import { Button, Card, HotkeyInput } from "../components/ui";
import { api, errorText } from "../lib/api";
import { useStore } from "../lib/store";

export function Soundboard() {
  const { snap, setSnap, toast } = useStore();
  const { sounds, stopAllHotkey } = snap.config;
  const [filter, setFilter] = useState<string | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const [importing, setImporting] = useState(false);

  const categories = [...new Set(sounds.map((s) => s.category))].sort();
  const visible = filter ? sounds.filter((s) => s.category === filter) : sounds;
  const edited = sounds.find((s) => s.id === editing);

  const importFiles = async () => {
    setImporting(true);
    try {
      const { sounds: added, errors } = await api.importSounds();
      if (added.length) setSnap((s) => ({ ...s, config: { ...s.config, sounds: [...s.config.sounds, ...added] } }));
      errors.forEach((e) => toast(e));
      if (added.length) toast(`Imported ${added.length} sound${added.length > 1 ? "s" : ""}`, "info");
    } catch (e) {
      toast(errorText(e));
    } finally {
      setImporting(false);
    }
  };

  const setStopHotkey = async (hotkey: string | null) => {
    try {
      await api.setStopAllHotkey(hotkey);
      setSnap((s) => ({ ...s, config: { ...s.config, stopAllHotkey: hotkey } }));
    } catch (e) {
      toast(errorText(e));
    }
  };

  const chip = (active: boolean) =>
    `rounded-full border px-3 py-1 text-xs transition-colors ${
      active ? "border-accent bg-accent-soft text-fg" : "border-line text-muted hover:text-fg"
    }`;

  return (
    <div className="grid gap-5 xl:grid-cols-[1fr_340px]">
      <Card
        title="Sounds"
        icon="grid"
        actions={
          <>
            <Button icon="stop" onClick={() => void api.stopAll()}>
              Stop all
            </Button>
            <Button variant="primary" icon="plus" disabled={importing} onClick={importFiles}>
              {importing ? "Importing…" : "Import"}
            </Button>
          </>
        }
      >
        {categories.length > 1 && (
          <div className="mb-4 flex flex-wrap gap-2">
            <button className={chip(filter === null)} onClick={() => setFilter(null)}>
              All
            </button>
            {categories.map((c) => (
              <button key={c} className={chip(filter === c)} onClick={() => setFilter(c)}>
                {c}
              </button>
            ))}
          </div>
        )}
        {visible.length === 0 ? (
          <div className="flex flex-col items-center gap-3 rounded-xl border border-dashed border-line py-16 text-center">
            <p className="text-sm text-muted">Import MP3, WAV, FLAC or OGG files to build your soundboard.</p>
            <Button variant="primary" icon="plus" onClick={importFiles}>
              Import sounds
            </Button>
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-3">
            {visible.map((s) => (
              <SoundPad key={s.id} sound={s} onEdit={() => setEditing(s.id)} />
            ))}
          </div>
        )}
      </Card>
      <div className="space-y-5">
        {edited && (
          <SoundEditor key={edited.id} sound={edited} categories={categories} onClose={() => setEditing(null)} />
        )}
        <Card title="Playback" icon="speaker">
          <div className="space-y-4">
            <SoundsVolume />
            <div>
              <span className="mb-1 block text-xs text-muted">Stop all sounds shortcut</span>
              <HotkeyInput value={stopAllHotkey} onChange={setStopHotkey} />
            </div>
            <p className="text-xs leading-relaxed text-muted">
              Shortcuts work while Voice Studio is in the background. Select a sound’s edit button to set its
              shortcut, volume, looping and retrigger behavior.
            </p>
          </div>
        </Card>
      </div>
    </div>
  );
}
