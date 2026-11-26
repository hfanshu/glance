import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";

interface DockItem {
  id: string;
  name: string;
  path: string;
  icon: string | null;
  running: boolean;
  pinned: boolean;
  minimized: boolean;
  windowCount: number;
}

interface DockState {
  items: DockItem[];
  iconSize: number;
  magnification: number;
  dark: boolean;
}

/// The macOS-style dock: a glass shelf at the bottom of the screen.
///
/// Magnification is computed per item from the hovered index so the items next to
/// the cursor grow too; widening the items (instead of scaling them in place) is
/// what pushes neighbours apart, which is the part that makes it feel like a dock.
export function DockRoot() {
  const [state, setState] = useState<DockState | null>(null);
  const [hovered, setHovered] = useState<number | null>(null);
  const [menu, setMenu] = useState<{ item: DockItem; x: number } | null>(null);

  useEffect(() => {
    void invoke<DockState>("get_dock")
      .then(setState)
      .catch((err: unknown) => console.error("get_dock failed", err));

    let disposed = false;
    const unlisteners: Array<() => void> = [];
    void listen<DockState>("dock-changed", (event) => setState(event.payload)).then((off) => {
      if (disposed) off();
      else unlisteners.push(off);
    });
    return () => {
      disposed = true;
      unlisteners.forEach((off) => off());
    };
  }, []);

  // The dock is its own document, so it must apply the theme itself.
  useEffect(() => {
    if (!state) return;
    document.documentElement.dataset.theme = state.dark ? "dark" : "light";
  }, [state]);

  // The menu opens above the shelf, so the window has to grow first: showing it
  // in an unsized window clips it for a frame, which looks like a stutter.
  const openMenu = useCallback((item: DockItem, x: number) => {
    void invoke("dock_set_menu", { open: true })
      .catch((err: unknown) => console.warn("dock_set_menu failed", err))
      .finally(() => setMenu({ item, x }));
  }, []);

  const closeMenu = useCallback(() => {
    setMenu(null);
    void invoke("dock_set_menu", { open: false });
  }, []);

  // Any click outside the context menu dismisses it.
  useEffect(() => {
    if (!menu) return;
    const dismiss = () => closeMenu();
    window.addEventListener("pointerdown", dismiss);
    return () => window.removeEventListener("pointerdown", dismiss);
  }, [menu, closeMenu]);

  const activate = useCallback((item: DockItem) => {
    void invoke("dock_activate", { id: item.id }).catch((err: unknown) =>
      console.warn("dock_activate failed", err),
    );
  }, []);

  const patchPinned = useCallback(async (item: DockItem, pinned: boolean) => {
    try {
      const next = await invoke<DockState>("dock_pin", { id: item.id, pinned });
      setState(next);
    } catch (err) {
      console.warn("dock_pin failed", err);
    }
  }, []);

  // Adds an application by path. Both the "+" button and drag-and-drop land here.
  const addPath = useCallback(async (path: string) => {
    try {
      const next = await invoke<DockState>("dock_add", { path });
      setState(next);
      return true;
    } catch (err) {
      console.warn("dock_add failed", err);
      return false;
    }
  }, []);

  const pickApp = useCallback(async () => {
    try {
      const selected = await openFileDialog({
        multiple: false,
        directory: false,
        title: "选择要添加到 Dock 的程序",
        filters: [{ name: "程序与快捷方式", extensions: ["exe", "lnk", "bat", "cmd"] }],
      });
      if (typeof selected === "string") await addPath(selected);
    } catch (err) {
      console.warn("file dialog failed", err);
    }
  }, [addPath]);

  const closeApp = useCallback((item: DockItem) => {
    void invoke("dock_close", { id: item.id }).catch((err: unknown) =>
      console.warn("dock_close failed", err),
    );
  }, []);

  // Dropping a file (or a shortcut) onto the dock pins it.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getCurrentWebviewWindow()
      .onDragDropEvent((event) => {
        if (event.payload.type !== "drop") return;
        const paths = event.payload.paths ?? [];
        void (async () => {
          for (const path of paths) await addPath(path);
        })();
      })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch((err: unknown) => console.warn("drag-drop unavailable", err));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [addPath]);

  const items = state?.items ?? [];
  const icon = state?.iconSize ?? 44;
  const magnification = state?.magnification ?? 1.55;

  const scaleOf = (index: number) => {
    if (hovered === null || magnification <= 1) return 1;
    const distance = Math.abs(index - hovered);
    const falloff = Math.max(0, 1 - distance / 3.0);
    return 1 + (magnification - 1) * falloff;
  };

  return (
    <div className="dock-root" onPointerLeave={() => setHovered(null)}>
      <div className="dock-bar">
        {items.length === 0 ? (
          <span className="dock-empty">没有可显示的应用</span>
        ) : (
          items.map((item, index) => {
            const scale = scaleOf(index);
            return (
              <button
                key={item.id}
                type="button"
                className="dock-item"
                data-running={item.running}
                style={{ width: Math.round(icon * scale) }}
                title={item.name}
                onPointerEnter={() => setHovered(index)}
                onFocus={() => setHovered(index)}
                onClick={() => activate(item)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  openMenu(item, event.clientX);
                }}
              >
                <span
                  className="dock-icon"
                  style={{ width: Math.round(icon * scale), height: Math.round(icon * scale) }}
                >
                  {item.icon ? (
                    <img src={item.icon} alt="" draggable={false} />
                  ) : (
                    <span className="dock-fallback">{item.name.slice(0, 1)}</span>
                  )}
                </span>
                {item.running ? <span className="dock-dot" aria-hidden="true" /> : null}
              </button>
            );
          })
        )}

        <button
          type="button"
          className="dock-add"
          title="添加应用"
          aria-label="添加应用"
          onClick={() => void pickApp()}
        >
          +
        </button>
      </div>

      {menu ? (
        <div
          className="dock-menu"
          style={{ left: menu.x }}
          onPointerDown={(event) => event.stopPropagation()}
        >
          <div className="dock-menu-title">{menu.item.name}</div>
          <button type="button" onClick={() => { activate(menu.item); closeMenu(); }}>
            {menu.item.running ? "切换到此应用" : "打开"}
          </button>
          {menu.item.running ? (
            <button type="button" onClick={() => { closeApp(menu.item); closeMenu(); }}>
              关闭窗口
            </button>
          ) : null}
          <button
            type="button"
            onClick={() => {
              void patchPinned(menu.item, !menu.item.pinned);
              closeMenu();
            }}
          >
            {menu.item.pinned ? "从 Dock 移除" : "固定到 Dock"}
          </button>
        </div>
      ) : null}
    </div>
  );
}
