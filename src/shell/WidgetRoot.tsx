import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";

import { SHADOW_PAD } from "../lib/constants";
import {
  EVENTS,
  getBootstrap,
  getWallpaper,
  setMode as setModeCommand,
  updateWidget,
  type Bootstrap,
  type ShellMode,
  type Telemetry,
  type WidgetConfig,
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
  const [widget, setWidget] = useState<WidgetConfig | null>(null);
  const [error, setError] = useState<string | null>(null);

  const mode = useShellStore((state) => state.mode);
  const setTelemetry = useShellStore((state) => state.setTelemetry);
  const setMode = useShellStore((state) => state.setMode);

  useEffect(() => {
    getBootstrap()
      .then((payload) => {
        setBootstrap(payload);
        setMode(payload.mode);
        setWidget(payload.config.widgets.find((entry) => entry.id === id) ?? null);
      })
      .catch((err: unknown) => {
        console.error("bootstrap failed", err);
        setError(String(err));
      });
  }, [id, setMode]);

  // Shell state drives the edit-mode affordances in every window.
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

  // Only the window that renders the numbers pays for the telemetry stream.
  useEffect(() => {
    if (kind !== "sysmon") return;
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    void listen<Telemetry>(EVENTS.telemetry, (event) => setTelemetry(event.payload)).then((off) => {
      if (disposed) off();
      else unlisteners.push(off);
    });
    return () => {
      disposed = true;
      unlisteners.forEach((off) => off());
    };
  }, [kind, setTelemetry]);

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

  const applyPatch = useCallback(
    (patch: Record<string, unknown>) => {
      void updateWidget(id, patch)
        .then((updated) => {
          setWidget(updated);
          // A size change moves the card rectangle, so the crop is stale.
          if (patch.size !== undefined) refreshWallpaper();
        })
        .catch((err: unknown) => console.warn("update_widget failed", err));
    },
    [id, refreshWallpaper],
  );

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

  if (!bootstrap || !widget) {
    // Keep the window transparent until the first frame is ready.
    return null;
  }

  const entry = widgetRegistry[kind] ?? widgetRegistry.clock;
  const Widget = entry.Component;
  const options = (widget.options ?? null) as Record<string, unknown> | null;

  return (
    <div
      className="box-border h-full w-full"
      style={{ padding: SHADOW_PAD }}
      data-mode={mode}
      data-size={widget.size}
    >
      <WidgetFrame widget={widget} mode={mode} onPatch={applyPatch}>
        <Widget id={id} size={widget.size} options={options} />
      </WidgetFrame>
    </div>
  );
}
