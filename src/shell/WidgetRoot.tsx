import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";

import { SHADOW_PAD } from "../lib/constants";
import {
  EVENTS,
  getBootstrap,
  getWallpaper,
  setMode as setModeCommand,
  type Bootstrap,
  type ShellMode,
  type Telemetry,
} from "../lib/ipc";
import { useShellStore } from "../lib/store";
import { widgetRegistry } from "../widgets/registry";
import { useDocumentTheme, WidgetFrame } from "./WidgetFrame";

interface WidgetRootProps {
  kind: string;
  id: string;
}

export function WidgetRoot({ kind, id }: WidgetRootProps) {
  const [bootstrap, setBootstrap] = useState<Bootstrap | null>(null);
  const [error, setError] = useState<string | null>(null);

  const mode = useShellStore((state) => state.mode);
  const setTelemetry = useShellStore((state) => state.setTelemetry);
  const setMode = useShellStore((state) => state.setMode);

  useEffect(() => {
    getBootstrap()
      .then((payload) => {
        setBootstrap(payload);
        setMode(payload.mode);
      })
      .catch((err: unknown) => {
        console.error("bootstrap failed", err);
        setError(String(err));
      });
  }, [setMode]);

  useEffect(() => {
    // Only windows that render the numbers pay for parsing the telemetry stream.
    if (kind !== "sysmon") return;
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    void Promise.all([
      listen<Telemetry>(EVENTS.telemetry, (event) => setTelemetry(event.payload)),
      listen<{ mode: ShellMode }>(EVENTS.shellState, (event) => setMode(event.payload.mode)),
    ]).then((handles) => {
      if (disposed) {
        handles.forEach((off) => off());
      } else {
        unlisteners.push(...handles);
      }
    });

    return () => {
      disposed = true;
      unlisteners.forEach((off) => off());
    };
  }, [kind, setMode, setTelemetry]);

  // Shell-state is cheap and every window needs it (edit-mode affordances).
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    void listen<{ mode: ShellMode }>(EVENTS.shellState, (event) => setMode(event.payload.mode)).then(
      (off) => {
        if (disposed) off();
        else unlisteners.push(off);
      },
    );
    return () => {
      disposed = true;
      unlisteners.forEach((off) => off());
    };
  }, [setMode]);

  // Esc leaves edit mode (docs/01 §5.1).
  useEffect(() => {
    if (mode !== "edit") return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        void setModeCommand("lock").catch((err) => console.warn("set_mode failed", err));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [mode]);

  useDocumentTheme(bootstrap?.theme ?? null, bootstrap?.material.actual ?? null);

  // The wallpaper frost is position-dependent, so it is sampled on mount and
  // again after a drag settles. Failure is silent: the plain tint stays.
  const usesWallpaper = bootstrap?.material.actual === "wallpaper";
  const refreshWallpaper = useCallback(() => {
    getWallpaper()
      .then((sample) => {
        const root = document.documentElement;
        root.style.setProperty("--wallpaper-image", `url("${sample.dataUrl}")`);
        // Keep the card see-through: flip the ink instead of whitening the glass.
        if (sample.luminance < 0.45) root.dataset.tone = "dark";
        else delete root.dataset.tone;
      })
      .catch((err: unknown) => console.warn("wallpaper sampling unavailable", err));
  }, []);

  useEffect(() => {
    if (usesWallpaper) refreshWallpaper();
  }, [usesWallpaper, refreshWallpaper]);

  useEffect(() => {
    if (!usesWallpaper) return;
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    void listen(EVENTS.wallpaperRefresh, () => refreshWallpaper()).then((off) => {
      if (disposed) off();
      else unlisteners.push(off);
    });

    return () => {
      disposed = true;
      unlisteners.forEach((off) => off());
    };
  }, [usesWallpaper, refreshWallpaper]);

  if (error) {
    return (
      <div
        className="flex h-full items-center justify-center text-[11px]"
        style={{ padding: SHADOW_PAD, color: "var(--fg-dim)" }}
      >
        组件启动失败
      </div>
    );
  }

  if (!bootstrap) {
    // Keep the window transparent until the first frame is ready.
    return null;
  }

  const widget = bootstrap.config.widgets.find((entry) => entry.id === id);
  const size = widget?.size ?? "md";
  const entry = widgetRegistry[kind] ?? widgetRegistry.clock;
  const Widget = entry.Component;

  return (
    <div
      className="box-border h-full w-full"
      style={{ padding: SHADOW_PAD }}
      data-mode={mode}
      data-size={size}
    >
      <WidgetFrame id={id} mode={mode} size={size}>
        <Widget id={id} size={size} options={widget?.options ?? null} />
      </WidgetFrame>
    </div>
  );
}
