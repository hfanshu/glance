import { useEffect, useState, type PropsWithChildren } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

import type { ShellMode, WidgetSize } from "../lib/ipc";

interface WidgetFrameProps {
  id: string;
  mode: ShellMode;
  size: WidgetSize;
}

/// The glass card itself: rounded, hairline edge, noise, shadow, and the edit-mode
/// drag grip. Everything visual is driven by CSS custom properties so the theme
/// can change without re-rendering.
export function WidgetFrame({ mode, size, children }: PropsWithChildren<WidgetFrameProps>) {
  const startDrag = (event: React.PointerEvent<HTMLDivElement>) => {
    // Left button only; the system drag is smoother than anything JS can do.
    if (event.button !== 0) return;
    event.preventDefault();
    void getCurrentWindow()
      .startDragging()
      .catch((err) => console.warn("startDragging failed", err));
  };

  return (
    <div className="widget-card" data-size={size}>
      {/* Frost layer: wallpaper sample (if any) under the theme tint. */}
      <div className="widget-frost" aria-hidden="true" />
      {mode === "edit" ? (
        <div
          className="grip"
          onPointerDown={startDrag}
          role="button"
          aria-label="拖动小组件"
          title="拖动"
        />
      ) : null}
      <div className="widget-content">{children}</div>
    </div>
  );
}

/** Applies the bootstrap theme to the document root once per window. */
export function useDocumentTheme(theme: { mode: string; accent: string } | null, material: string | null) {
  const [applied, setApplied] = useState(false);

  useEffect(() => {
    if (!theme || applied) return;
    const root = document.documentElement;
    root.dataset.theme = theme.mode;
    if (material) root.dataset.material = material;
    if (theme.accent.startsWith("#")) {
      root.style.setProperty("--accent", theme.accent);
    }
    setApplied(true);
  }, [theme, material, applied]);
}
