import { useState } from "react";
import { Icon } from "./components/icons";
import type { IconName } from "./components/icons";
import { useStatus } from "./components/panels";
import { AppSettings } from "./pages/AppSettings";
import { AudioSettings } from "./pages/AudioSettings";
import { Dashboard } from "./pages/Dashboard";
import { Effects } from "./pages/Effects";
import { Soundboard } from "./pages/Soundboard";
import { api } from "./lib/api";
import { useStore } from "./lib/store";

export type Page = "dashboard" | "soundboard" | "effects" | "audio" | "app";

const NAV: { id: Page; label: string; icon: IconName }[] = [
  { id: "dashboard", label: "Dashboard", icon: "home" },
  { id: "soundboard", label: "Soundboard", icon: "grid" },
  { id: "effects", label: "Voice effects", icon: "wand" },
  { id: "audio", label: "Audio settings", icon: "sliders" },
  { id: "app", label: "Settings", icon: "cog" },
];

function Sidebar({ page, go }: { page: Page; go: (p: Page) => void }) {
  const { snap, patchConfig } = useStore();
  const status = useStatus();
  const live = status.output.state === "running";
  const muted = snap.config.micMuted;
  return (
    <nav className="flex w-56 shrink-0 flex-col border-r border-line bg-surface p-3" aria-label="Main">
      <div className="mb-6 flex items-center gap-2.5 px-2 pt-2">
        <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-accent-strong">
          <Icon name="mic" size={16} className="text-white" />
        </div>
        <span className="text-[15px] font-semibold">Voice Studio</span>
      </div>
      <ul className="space-y-1">
        {NAV.map((n) => (
          <li key={n.id}>
            <button
              onClick={() => go(n.id)}
              aria-current={page === n.id ? "page" : undefined}
              className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-[13px] transition-colors ${
                page === n.id ? "bg-accent-soft text-fg" : "text-muted hover:bg-raised hover:text-fg"
              }`}
            >
              <Icon name={n.icon} className={page === n.id ? "text-accent" : ""} />
              {n.label}
            </button>
          </li>
        ))}
      </ul>
      <div className="mt-auto space-y-2">
        <button
          onClick={() => {
            patchConfig({ micMuted: !muted });
            void api.setMuted("mic", !muted);
          }}
          className={`flex w-full items-center justify-center gap-2 rounded-lg border py-2 text-[13px] font-medium ${
            muted ? "border-danger/40 bg-danger/10 text-danger" : "border-line bg-raised text-fg hover:border-accent/50"
          }`}
        >
          <Icon name={muted ? "micOff" : "mic"} size={14} />
          {muted ? "Mic muted" : "Mute mic"}
        </button>
        <div className="flex items-center gap-2 px-2 text-xs text-muted">
          <span className={`h-2 w-2 rounded-full ${live ? "bg-ok" : "bg-danger"}`} />
          {live ? "Virtual mic live" : "Output offline"}
        </div>
      </div>
    </nav>
  );
}

export default function App() {
  const [page, setPage] = useState<Page>("dashboard");
  const title = NAV.find((n) => n.id === page)!.label;
  return (
    <div className="flex h-screen">
      <Sidebar page={page} go={setPage} />
      <main className="flex-1 overflow-y-auto">
        <div className="mx-auto max-w-[1400px] p-6">
          <h1 className="mb-5 text-xl font-semibold">{title}</h1>
          {page === "dashboard" && <Dashboard go={setPage} />}
          {page === "soundboard" && <Soundboard />}
          {page === "effects" && <Effects />}
          {page === "audio" && <AudioSettings />}
          {page === "app" && <AppSettings />}
        </div>
      </main>
    </div>
  );
}
