import { createContext, useCallback, useContext, useEffect, useMemo, useState, useSyncExternalStore } from "react";
import type { ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "./api";
import type { AppConfig, Snapshot, Tick } from "./api";

// ---- Engine tick (30 Hz): kept outside React state so only subscribers re-render. ----

let latestTick: Tick | null = null;
const tickListeners = new Set<() => void>();

void listen<Tick>("engine-tick", (e) => {
  latestTick = e.payload;
  tickListeners.forEach((l) => l());
});

const subscribeTick = (l: () => void) => {
  tickListeners.add(l);
  return () => void tickListeners.delete(l);
};

/** Raw tick callback, for components that animate the DOM directly (meters). */
export function onTick(cb: (t: Tick) => void) {
  return subscribeTick(() => latestTick && cb(latestTick));
}

/** Selector must return a primitive (or a stable value) so unchanged ticks don't re-render. */
export function useTick<T>(select: (t: Tick | null) => T): T {
  return useSyncExternalStore(subscribeTick, () => select(latestTick));
}

export const usePlaying = () => {
  const key = useTick((t) => (t ? t.playing.join(",") : ""));
  return useMemo(() => new Set(key ? key.split(",").map(Number) : []), [key]);
};

// ---- App snapshot (config, devices, presets) ----

interface Store {
  snap: Snapshot;
  /** Optimistically patch the local config (the backend call is made by the caller). */
  patchConfig: (patch: Partial<AppConfig>) => void;
  setSnap: (f: (s: Snapshot) => Snapshot) => void;
  reload: () => Promise<void>;
  toast: (msg: string, kind?: "error" | "info") => void;
}

const Ctx = createContext<Store | null>(null);

export function useStore() {
  const s = useContext(Ctx);
  if (!s) throw new Error("useStore outside StoreProvider");
  return s;
}

interface Toast {
  id: number;
  msg: string;
  kind: "error" | "info";
}

export function StoreProvider({ children }: { children: ReactNode }) {
  const [snap, setSnapState] = useState<Snapshot | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);

  const reload = useCallback(async () => {
    try {
      setSnapState(await api.snapshot());
    } catch (e) {
      setLoadError(errorText(e));
    }
  }, []);

  useEffect(() => {
    void reload();
    const un = listen<AppConfig>("config-changed", (e) =>
      setSnapState((s) => (s ? { ...s, config: e.payload } : s)),
    );
    return () => void un.then((f) => f());
  }, [reload]);

  const toast = useCallback((msg: string, kind: "error" | "info" = "error") => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t, { id, msg, kind }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), 5000);
  }, []);

  const store = useMemo<Store | null>(
    () =>
      snap && {
        snap,
        patchConfig: (patch) => setSnapState((s) => s && { ...s, config: { ...s.config, ...patch } }),
        setSnap: (f) => setSnapState((s) => s && f(s)),
        reload,
        toast,
      },
    [snap, reload, toast],
  );

  if (!store) {
    return (
      <div className="flex h-screen items-center justify-center text-sm text-muted">
        {loadError ? `Could not start: ${loadError}` : "Starting audio engine…"}
      </div>
    );
  }

  return (
    <Ctx.Provider value={store}>
      {children}
      <div className="pointer-events-none fixed right-4 bottom-4 z-50 flex flex-col gap-2" role="status">
        {toasts.map((t) => (
          <div
            key={t.id}
            className={`pointer-events-auto max-w-sm rounded-lg border px-4 py-3 text-sm shadow-lg ${
              t.kind === "error" ? "border-danger/40 bg-[#2a1418] text-red-200" : "border-line bg-raised text-fg"
            }`}
          >
            {t.msg}
          </div>
        ))}
      </div>
    </Ctx.Provider>
  );
}
