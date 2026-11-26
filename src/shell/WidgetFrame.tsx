import { useEffect, useState, type PropsWithChildren } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Lock, MoreHorizontal } from "lucide-react";

import type { ShellMode, WidgetConfig } from "../lib/ipc";
import { WidgetMenu } from "./WidgetMenu";

interface WidgetFrameProps {
  widget: WidgetConfig;
  mode: ShellMode;
  onPatch: (patch: Record<string, unknown>) => void;
}

/// The glass card itself: rounded, hairline edge, frost layer, and the edit-mode
/// affordances (drag grip, lock badge, options button).
export function WidgetFrame({
  widget,
  mode,
  onPatch,
  children,
}: PropsWithChildren<WidgetFrameProps>) {
  const [menuOpen, setMenuOpen] = useState(false);
  const editing = mode === "edit";

  // Leaving edit mode must not leave a stale popover behind.
  useEffect(() => {
    if (!editing) setMenuOpen(false);
  }, [editing]);

  const startDrag = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    if (widget.locked) return;
    // The system drag is smoother than anything JS can do, and it needs the
    // window to be activatable - which edit mode guarantees.
    void getCurrentWindow()
      .startDragging()
      .catch((err) => console.warn("startDragging failed", err));
  };

  return (
    <div className="widget-card" data-size={widget.size}>
      {/* Frost layer: wallpaper sample (if any) under the theme tint. */}
      <div className="widget-frost" aria-hidden="true" />

      {editing && !widget.locked ? (
        <div
          className="grip"
          onPointerDown={startDrag}
          role="button"
          aria-label="拖动小组件"
          title="拖动"
        />
      ) : null}

      {editing && widget.locked ? (
        <div className="lock-badge" title="位置已锁定">
          <Lock size={11} strokeWidth={2.4} />
        </div>
      ) : null}

      {editing ? (
        <button
          type="button"
          className="menu-button"
          aria-label="小组件选项"
          data-open={menuOpen}
          onClick={() => setMenuOpen((open) => !open)}
        >
          <MoreHorizontal size={14} strokeWidth={2.2} />
        </button>
      ) : null}

      {menuOpen ? (
        <WidgetMenu widget={widget} onPatch={onPatch} onClose={() => setMenuOpen(false)} />
      ) : null}

      <div className="widget-content">{children}</div>
    </div>
  );
}

/** Applies the bootstrap theme to the document root once per window. */
export function useDocumentTheme(
  theme: { mode: string; accent: string } | null,
  material: string | null,
) {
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
