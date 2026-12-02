import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { Trash } from "./Trash";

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
  autoHide?: boolean;
  dark: boolean;
}

/// The macOS-style dock: a glass shelf at the bottom of the screen.
///
/// macOS "poof": the removed icon swells and fades at the drop point.
function puffAway(icon: string | null | undefined, x: number, y: number) {
  const node = document.createElement("img");
  node.src = icon ?? "";
  node.className = "dock-poof";
  node.style.left = `${x}px`;
  node.style.top = `${y}px`;
  document.body.appendChild(node);
  window.setTimeout(() => node.remove(), 420);
}

/// True when a drag position (physical pixels) lands on the trash icon.
function isOverTrash(position: { x: number; y: number } | undefined) {
  if (!position) return false;
  const scale = window.devicePixelRatio || 1;
  const target = document.elementFromPoint(position.x / scale, position.y / scale);
  return !!(target && target.closest(".dock-trash"));
}

/// Magnification is computed per item from the hovered index so the items next to
/// the cursor grow too; widening the items (instead of scaling them in place) is
/// what pushes neighbours apart, which is the part that makes it feel like a dock.
///
/// Reordering uses pointer events rather than HTML5 drag-and-drop: the dock lives
/// in a non-activating window where native drag sessions are unreliable, and
/// pointer tracking also lets us draw a live insertion gap.
export function DockRoot() {
  const [state, setState] = useState<DockState | null>(null);
  const [hovered, setHovered] = useState<number | null>(null);
  // Item id currently doing the macOS launch bounce.
  const [bouncing, setBouncing] = useState<string | null>(null);
  const hideTimer = useRef<number | null>(null);
  // A file is being dragged over the trash.
  const [overTrash, setOverTrash] = useState(false);
  const [menu, setMenu] = useState<{ item: DockItem | null; x: number } | null>(null);
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [dropIndex, setDropIndex] = useState<number | null>(null);

  // Latest snapshot for the drag handler, which outlives a render.
  const stateRef = useRef<DockState | null>(null);
  stateRef.current = state;
  const dropRef = useRef<number | null>(null);
  /// Set right after a drag so the trailing click does not also launch the app.
  const justDragged = useRef(false);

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

  const openMenu = useCallback((item: DockItem | null, x: number) => {
    setMenu({ item, x });
    void invoke("dock_set_menu", { open: true }).catch((err: unknown) =>
      console.warn("dock_set_menu failed", err),
    );
  }, []);

  const [autostart, setAutostart] = useState<boolean | null>(null);
  useEffect(() => {
    if (menu?.item != null) return;
    void invoke<boolean>("get_autostart")
      .then(setAutostart)
      .catch((err: unknown) => console.warn("get_autostart failed", err));
  }, [menu]);

  const toggleAutostart = useCallback(async () => {
    try {
      setAutostart(await invoke<boolean>("set_autostart", { enabled: !autostart }));
    } catch (err) {
      console.warn("set_autostart failed", err);
    }
  }, [autostart]);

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
    // macOS bounces the icon while a not-yet-running app starts.
    if (!item.running) {
      setBouncing(item.id);
      window.setTimeout(() => setBouncing((current) => (current === item.id ? null : current)), 900);
    }
    void invoke("dock_activate", { id: item.id }).catch((err: unknown) =>
      console.warn("dock_activate failed", err),
    );
  }, []);

  const closeApp = useCallback((item: DockItem) => {
    void invoke("dock_close", { id: item.id }).catch((err: unknown) =>
      console.warn("dock_close failed", err),
    );
  }, []);

  const patchPinned = useCallback(async (item: DockItem, pinned: boolean) => {
    try {
      setState(await invoke<DockState>("dock_pin", { id: item.id, pinned }));
    } catch (err) {
      console.warn("dock_pin failed", err);
    }
  }, []);

  const addPath = useCallback(async (path: string) => {
    try {
      setState(await invoke<DockState>("dock_add", { path }));
    } catch (err) {
      console.warn("dock_add failed", err);
    }
  }, []);

  const moveItem = useCallback(async (id: string, index: number) => {
    try {
      setState(await invoke<DockState>("dock_move", { id, index }));
    } catch (err) {
      console.warn("dock_move failed", err);
    }
  }, []);

  // The dock cannot take focus, so the searchable list is its own window.
  const pickApp = useCallback(() => {
    void invoke("dock_open_picker", { mode: "add" }).catch((err: unknown) =>
      console.warn("dock_open_picker failed", err),
    );
  }, []);

  // Pointer drag: measure the item centres once, then track the insertion gap.
  const beginDrag = useCallback(
    (event: React.PointerEvent<HTMLElement>, index: number) => {
      if (event.button !== 0) return;
      const centers = Array.from(document.querySelectorAll<HTMLElement>(".dock-item")).map(
        (node) => {
          const rect = node.getBoundingClientRect();
          return rect.left + rect.width / 2;
        },
      );
      const startX = event.clientX;
      const startY = event.clientY;
      let moved = false;

      const onMove = (moveEvent: PointerEvent) => {
        // A click with a shaky hand must stay a click: require real travel in any
        // direction, not just a couple of horizontal pixels.
        const travel = Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY);
        if (!moved && travel < 10) return;
        moved = true;
        setDragIndex(index);
        let target = centers.findIndex((center) => moveEvent.clientX < center);
        if (target === -1) target = centers.length;
        dropRef.current = target;
        setDropIndex(target);
      };

      const onUp = (upEvent: PointerEvent) => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        const target = dropRef.current;
        dropRef.current = null;
        setDragIndex(null);
        setDropIndex(null);
        if (!moved || target === null) return;

        // Dragging an icon off the shelf removes it, the way macOS does.
        const bar = document.querySelector<HTMLElement>(".dock-bar")?.getBoundingClientRect();
        const droppedOutside = bar ? upEvent.clientY < bar.top - 12 : false;
        const draggedItem = stateRef.current?.items[index];
        if (droppedOutside && draggedItem?.pinned) {
          justDragged.current = true;
          puffAway(draggedItem.icon, upEvent.clientX, upEvent.clientY);
          void patchPinned(draggedItem, false);
          return;
        }

        const items = stateRef.current?.items ?? [];
        const dragged = items[index];
        if (!dragged) return;
        // How many pinned icons end up in front of the dropped one (not counting
        // the dragged icon itself, which is being moved).
        const before = items
          .slice(0, target)
          .filter((item, itemIndex) => item.pinned && itemIndex !== index).length;
        // Where the dragged icon already is. Landing on its own slot is not a move,
        // so the gesture stays a click and the app still opens.
        const current = items.slice(0, index).filter((item) => item.pinned).length;
        if (before === current) return;

        justDragged.current = true;
        void moveItem(dragged.id, before);
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
    },
    [moveItem],
  );

  // Auto-hide: the shelf slides out of view until the pointer nears the bottom edge.
  const autoHide = state?.autoHide ?? false;
  useEffect(() => {
    if (!autoHide) {
      void invoke("dock_set_hidden", { hidden: false });
      return;
    }
    const slide = (hidden: boolean) => {
      void invoke("dock_set_hidden", { hidden }).catch((err: unknown) =>
        console.warn("dock_set_hidden failed", err),
      );
    };
    const timer = window.setTimeout(() => slide(true), 900);
    const bar = document.querySelector(".dock-bar");
    const onEnter = () => {
      if (hideTimer.current !== null) {
        window.clearTimeout(hideTimer.current);
        hideTimer.current = null;
      }
      slide(false);
    };
    const onLeave = () => {
      hideTimer.current = window.setTimeout(() => {
        hideTimer.current = null;
        slide(true);
      }, 700) as unknown as number;
    };
    bar?.addEventListener("pointerenter", onEnter);
    bar?.addEventListener("pointerleave", onLeave);
    return () => {
      window.clearTimeout(timer);
      if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
      bar?.removeEventListener("pointerenter", onEnter);
      bar?.removeEventListener("pointerleave", onLeave);
    };
  }, [autoHide]);

  // Dropping a file (or a shortcut) onto the dock pins it.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getCurrentWebviewWindow()
      .onDragDropEvent((event) => {
        if (event.payload.type === "over") {
          setOverTrash(isOverTrash(event.payload.position));
          return;
        }
        if (event.payload.type === "leave") {
          setOverTrash(false);
          return;
        }
        if (event.payload.type !== "drop") return;
        setOverTrash(false);
        // Narrowing is lost inside the async closure, so copy the paths out.
        const paths = event.payload.paths ?? [];
        if (paths.length > 0 && isOverTrash(event.payload.position)) {
          void invoke("trash_delete", { paths }).catch((err: unknown) =>
            console.warn("trash_delete failed", err),
          );
          return;
        }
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

  // The window is wider than the shelf (room for magnification), so the front end
  // reports the real bar rectangle: everything outside it must stay click-through
  // or the empty margins swallow clicks aimed at the window behind.
  useEffect(() => {
    const sync = () => {
      const bar = document.querySelector<HTMLElement>(".dock-bar");
      if (!bar) return;
      const rect = bar.getBoundingClientRect();
      const padX = 2;
      void invoke("dock_set_hit_area", {
        left: Math.max(0, Math.floor(rect.left - padX)),
        top: Math.max(0, Math.floor(rect.top)),
        right: Math.min(window.innerWidth, Math.ceil(rect.right + padX)),
        bottom: Math.min(window.innerHeight, Math.ceil(rect.bottom)),
      }).catch((err: unknown) => console.warn("dock_set_hit_area failed", err));

      // A magnified icon grows above the shelf; the region has to open up there or
      // the grown part of the icon is clipped away.
      const nodes = [...document.querySelectorAll<HTMLElement>(".dock-item, .dock-add, .dock-folder")];
      let halo: number[] | null = null;
      if (hovered !== null && nodes.length > 0) {
        let left = Number.POSITIVE_INFINITY;
        let right = Number.NEGATIVE_INFINITY;
        nodes.forEach((node) => {
          const box = node.getBoundingClientRect();
          left = Math.min(left, box.left);
          right = Math.max(right, box.right);
        });
        const base = state?.iconSize ?? 44;
        const factor = state?.magnification ?? 1.55;
        const growth = Math.ceil((base * (factor - 1)) / 2) + 8;
        halo = [
          Math.max(0, Math.floor(left - growth)),
          Math.max(0, Math.floor(rect.top - base * (factor - 1) - 30)),
          Math.min(window.innerWidth, Math.ceil(right + growth)),
          Math.ceil(rect.top + 2),
        ];
      }
      void invoke("dock_set_halo", { halo }).catch((err: unknown) =>
        console.warn("dock_set_halo failed", err),
      );
    };

    sync();
    // Magnification changes the bar width over ~130ms; re-measure afterwards.
    const trailing = window.setTimeout(sync, 220);
    return () => window.clearTimeout(trailing);
  }, [hovered, state?.items.length, state?.iconSize, state?.magnification]);

  const items = state?.items ?? [];
  const icon = state?.iconSize ?? 44;
  const magnification = state?.magnification ?? 1.55;

  // Magnification pauses while dragging: growing neighbours would move the very
  // gaps the drop marker is measured against.
  const activeHover = dragIndex === null ? hovered : null;

  const scaleOf = (index: number) => {
    if (activeHover === null || magnification <= 1) return 1;
    const distance = Math.abs(index - activeHover);
    const falloff = Math.max(0, 1 - distance / 3.0);
    return 1 + (magnification - 1) * falloff;
  };

  const nodes = items.map((item, index) => {
    const scale = scaleOf(index);
    return (
      <button
        key={item.id}
        type="button"
        className="dock-item"
        data-running={item.running}
        data-dragging={dragIndex === index}
        data-bounce={bouncing === item.id}
        data-hovered={hovered === index}
        style={{ width: Math.round(icon * scale) }}
        title={item.name}
        onPointerEnter={() => setHovered(index)}
        onPointerDown={(event) => beginDrag(event, index)}
        onClick={() => {
          // A drag ends with a click; do not also launch the app.
          if (justDragged.current) {
            justDragged.current = false;
            return;
          }
          activate(item);
        }}
        onContextMenu={(event) => {
          event.preventDefault();
          openMenu(item, event.clientX);
        }}
      >
        {hovered === index ? <span className="dock-hover-label">{item.name}</span> : null}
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
  });

  if (dropIndex !== null) {
    nodes.splice(
      dropIndex,
      0,
      <span key="drop-marker" className="dock-drop-marker" aria-hidden="true" />,
    );
  }

  return (
    <div className="dock-root" onPointerLeave={() => setHovered(null)}>
      <div
        className="dock-bar"
        data-dragging={dragIndex !== null}
        style={
          {
            // The hover label only has to clear a magnified icon when the effect is on.
            "--dock-label-lift": (state?.magnification ?? 1) > 1.01 ? "34px" : "9px",
          } as React.CSSProperties
        }
        onContextMenu={(event) => {
          // Icons and the "+" button handle their own context menu.
          if ((event.target as HTMLElement).closest(".dock-item, .dock-add")) return;
          event.preventDefault();
          openMenu(null, event.clientX);
        }}
      >
        {items.length === 0 ? <span className="dock-empty">没有可显示的应用</span> : nodes}

        <button
          type="button"
          className="dock-folder"
          title="所有程序"
          aria-label="所有程序"
          onClick={() =>
            void invoke("dock_open_picker", { mode: "launch" }).catch((err: unknown) =>
              console.warn("dock_open_picker failed", err),
            )
          }
        >
          <svg width="19" height="19" viewBox="0 0 20 20" aria-hidden="true">
            <rect x="2.5" y="2.5" width="6.4" height="6.4" rx="1.9" />
            <rect x="11.1" y="2.5" width="6.4" height="6.4" rx="1.9" />
            <rect x="2.5" y="11.1" width="6.4" height="6.4" rx="1.9" />
            <rect x="11.1" y="11.1" width="6.4" height="6.4" rx="1.9" />
          </svg>
        </button>

        <button
          type="button"
          className="dock-add"
          title="添加应用"
          aria-label="添加应用"
          onClick={() => void pickApp()}
        >
          +
        </button>

        <span className="dock-divider" aria-hidden="true" />
        <Trash highlighted={overTrash} />
      </div>

      {menu ? (
        <div
          className="dock-menu"
          style={{ left: menu.x }}
          onPointerDown={(event) => event.stopPropagation()}
        >
          {menu.item ? (
            <>
              <div className="dock-menu-title">{menu.item.name}</div>
              <button
                type="button"
                onClick={() => {
                  activate(menu.item!);
                  closeMenu();
                }}
              >
                {menu.item.running ? "切换到此应用" : "打开"}
              </button>
              {menu.item.running ? (
                <button
                  type="button"
                  onClick={() => {
                    closeApp(menu.item!);
                    closeMenu();
                  }}
                >
                  关闭窗口
                </button>
              ) : null}
              {menu.item.path ? (
                <button
                  type="button"
                  onClick={() => {
                    void invoke("reveal_path", { path: menu.item!.path }).catch((err: unknown) =>
                      console.warn("reveal_path failed", err),
                    );
                    closeMenu();
                  }}
                >
                  在资源管理器中显示
                </button>
              ) : null}
              <button
                type="button"
                onClick={() => {
                  void patchPinned(menu.item!, !menu.item!.pinned);
                  closeMenu();
                }}
              >
                {menu.item.pinned ? "从 Dock 移除" : "固定到 Dock"}
              </button>
            </>
          ) : (
            <>
              <div className="dock-menu-title">Glance</div>
              <button type="button" onClick={() => void toggleAutostart()}>
                <span>开机自启</span>
                <span className="dock-menu-check" data-on={autostart === true}>
                  {autostart === null ? "…" : autostart ? "开" : "关"}
                </span>
              </button>
              <button
                type="button"
                onClick={() => {
                  void invoke("set_dock_auto_hide", { enabled: !autoHide }).catch((err: unknown) =>
                    console.warn("set_dock_auto_hide failed", err),
                  );
                  closeMenu();
                }}
              >
                <span>自动隐藏 Dock</span>
                <span className="dock-menu-check" data-on={autoHide}>
                  {autoHide ? "开" : "关"}
                </span>
              </button>
              <button
                type="button"
                onClick={() => {
                  closeMenu();
                  void invoke("quit").catch((err: unknown) => console.warn("quit failed", err));
                }}
              >
                退出 Glance
              </button>
            </>
          )}
        </div>
      ) : null}
    </div>
  );
}
