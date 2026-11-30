import { Card, Toggle } from "../components/ui";
import { api, errorText } from "../lib/api";
import { useStore } from "../lib/store";

export function AppSettings() {
  const { snap, setSnap, toast } = useStore();
  const { minimizeToTray } = snap.config;

  const apply = async (tray: boolean, autostart: boolean) => {
    const prev = { tray: minimizeToTray, autostart: snap.autostart };
    setSnap((s) => ({ ...s, autostart, config: { ...s.config, minimizeToTray: tray } }));
    try {
      await api.setAppSettings(tray, autostart);
    } catch (e) {
      toast(errorText(e));
      setSnap((s) => ({ ...s, autostart: prev.autostart, config: { ...s.config, minimizeToTray: prev.tray } }));
    }
  };

  const row = (title: string, desc: string, checked: boolean, onChange: (v: boolean) => void) => (
    <div className="flex items-center gap-4 border-b border-line/60 py-4 first:pt-0 last:border-0 last:pb-0">
      <div className="flex-1">
        <div className="text-[13px] font-medium">{title}</div>
        <div className="text-xs text-muted">{desc}</div>
      </div>
      <Toggle label={title} checked={checked} onChange={onChange} />
    </div>
  );

  return (
    <div className="max-w-2xl space-y-5">
      <Card title="Application" icon="cog">
        {row(
          "Start with Windows",
          "Launch Voice Studio minimized to the tray when you sign in.",
          snap.autostart,
          (v) => void apply(minimizeToTray, v),
        )}
        {row(
          "Keep running in the tray",
          "Closing the window keeps your virtual mic and hotkeys active. Quit from the tray icon.",
          minimizeToTray,
          (v) => void apply(v, snap.autostart),
        )}
      </Card>
      <Card title="About" icon="mic">
        <p className="text-[13px] leading-relaxed text-muted">
          Voice Studio mixes your microphone, voice effects and soundboard into one stream and sends it to a
          virtual audio cable. Other apps record it from the cable’s output side. Settings are saved automatically.
        </p>
      </Card>
    </div>
  );
}
