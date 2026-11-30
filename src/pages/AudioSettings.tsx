import { useState } from "react";
import { MicPanel, OutputPanel, useDeviceChange, useStatus } from "../components/panels";
import { Button, Card, Select } from "../components/ui";
import { api, errorText } from "../lib/api";
import { useStore } from "../lib/store";

const LATENCIES = [10, 20, 30, 50, 80, 120];

export function AudioSettings() {
  const { snap, setSnap, toast } = useStore();
  const status = useStatus();
  const change = useDeviceChange();
  const [busy, setBusy] = useState(false);

  const refresh = async () => {
    try {
      const devices = await api.refreshDevices();
      setSnap((s) => ({ ...s, devices }));
    } catch (e) {
      toast(errorText(e));
    }
  };

  const restart = async () => {
    setBusy(true);
    try {
      await api.restartEngine();
    } catch (e) {
      toast(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const row = (k: string, v: string | number) => (
    <div className="flex justify-between border-b border-line/60 py-2 last:border-0">
      <dt className="text-muted">{k}</dt>
      <dd className="text-fg tabular-nums">{v}</dd>
    </div>
  );

  return (
    <div className="grid gap-5 xl:grid-cols-2">
      <MicPanel />
      <OutputPanel />
      <Card title="Engine" icon="sliders" actions={<Button icon="refresh" onClick={refresh}>Rescan devices</Button>}>
        <div className="space-y-4">
          <Select
            label="Buffer latency (lower is snappier, higher survives CPU spikes)"
            value={String(snap.config.latencyMs)}
            onChange={(v) => change({ latencyMs: Number(v) })}
            options={LATENCIES.map((ms) => ({ value: String(ms), label: `${ms} ms` }))}
          />
          <Button icon="refresh" disabled={busy} onClick={restart}>
            {busy ? "Restarting…" : "Restart audio engine"}
          </Button>
        </div>
      </Card>
      <Card title="Diagnostics" icon="cog">
        <dl className="text-[13px]">
          {row("Sample rate", status.sampleRate ? `${status.sampleRate} Hz` : "—")}
          {row("Input", status.input.device ?? status.input.error ?? "—")}
          {row("Output", status.output.device ?? status.output.error ?? "—")}
          {row("Buffer underruns", status.underruns)}
          {row("Buffer overruns", status.overruns)}
        </dl>
        <p className="mt-3 text-xs text-muted">
          Occasional underruns are normal when devices start. A steadily rising count means the latency is too low
          for this machine.
        </p>
      </Card>
    </div>
  );
}
