import { MicPanel, OutputPanel, PresetPicker, SoundPad, SoundsVolume } from "../components/panels";
import { Button, Card } from "../components/ui";
import { api } from "../lib/api";
import { useStore } from "../lib/store";
import type { Page } from "../App";

export function Dashboard({ go }: { go: (p: Page) => void }) {
  const { snap } = useStore();
  const sounds = snap.config.sounds.slice(0, 12);
  return (
    <div className="grid gap-5 xl:grid-cols-2">
      <MicPanel />
      <OutputPanel />
      <Card
        title="Voice"
        icon="wand"
        className="xl:col-span-2"
        actions={<Button onClick={() => go("effects")}>Customize</Button>}
      >
        <PresetPicker compact />
      </Card>
      <Card
        title="Soundboard"
        icon="grid"
        className="xl:col-span-2"
        actions={
          <>
            <Button icon="stop" onClick={() => void api.stopAll()}>
              Stop all
            </Button>
            <Button onClick={() => go("soundboard")}>Manage</Button>
          </>
        }
      >
        <div className="mb-4 max-w-md">
          <SoundsVolume />
        </div>
        {sounds.length === 0 ? (
          <p className="text-sm text-muted">No sounds yet. Import MP3, WAV or FLAC files on the Soundboard page.</p>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-3">
            {sounds.map((s) => (
              <SoundPad key={s.id} sound={s} />
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}
