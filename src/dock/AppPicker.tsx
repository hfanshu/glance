import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { Pin, Search } from "lucide-react";

interface InstalledApp {
  name: string;
  path: string;
  category: string;
}

/// Section order; mirrors `CATEGORY_ORDER` in `dock/mod.rs`.
const CATEGORY_ORDER = [
  "AI 工具",
  "编辑器 / IDE",
  "终端 / Shell",
  "数据库",
  "接口调试",
  "容器 / 虚拟化",
  "开发工具",
  "办公文档",
  "设计",
  "媒体影音",
  "沟通社交",
  "浏览器",
  "游戏",
  "系统工具",
  "云存储",
  "其他",
];

/// Two jobs share one panel:
/// - `add` (from the "+" button): pin the chosen app to the dock.
/// - `launch` (from the "all programmes" folder): start it immediately, with a
///   pin affordance for the ones worth keeping.
type PickerMode = "add" | "launch";

export function AppPicker() {
  const [apps, setApps] = useState<InstalledApp[] | null>(null);
  const [mode, setMode] = useState<PickerMode>("add");
  const [query, setQuery] = useState("");
  const [busyPath, setBusyPath] = useState<string | null>(null);
  const [pinned, setPinned] = useState<string | null>(null);
  // Icons arrive in batches: extracting ~250 shell icons up front would stall the
  // list for seconds on first open.
  const [icons, setIcons] = useState<Record<string, string | null>>({});
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    void invoke<InstalledApp[]>("list_installed_apps")
      .then(setApps)
      .catch((err: unknown) => console.error("list_installed_apps failed", err));
    void invoke<string>("get_picker_mode")
      .then((value) => setMode(value === "launch" ? "launch" : "add"))
      .catch((err: unknown) => console.warn("get_picker_mode failed", err));
    inputRef.current?.focus();
  }, []);

  // The window stays alive between openings, so the mode can change underneath.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen<string>("picker-mode", (event) => {
      setMode(event.payload === "launch" ? "launch" : "add");
      inputRef.current?.focus();
    }).then((off) => {
      if (disposed) off();
      else unlisten = off;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") void invoke("dock_close_picker");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => {
    if (!apps) return;
    let cancelled = false;
    const chunkSize = 24;
    void (async () => {
      for (let offset = 0; offset < apps.length; offset += chunkSize) {
        if (cancelled) return;
        const slice = apps.slice(offset, offset + chunkSize);
        try {
          const batch = await invoke<(string | null)[]>("app_icons", {
            paths: slice.map((app) => app.path),
          });
          if (cancelled) return;
          setIcons((prev) => {
            const next = { ...prev };
            slice.forEach((app, index) => {
              next[app.path] = batch[index] ?? null;
            });
            return next;
          });
        } catch (err) {
          console.warn("app_icons failed", err);
          return;
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [apps]);

  const filtered = useMemo(() => {
    const all = apps ?? [];
    const needle = query.trim().toLowerCase();
    if (!needle) return all;
    return all.filter((app) => app.name.toLowerCase().includes(needle));
  }, [apps, query]);

  // Sections keep a fixed order so the layout does not shuffle between openings.
  const groups = useMemo(() => {
    const buckets = new Map<string, InstalledApp[]>();
    for (const app of filtered) {
      const key = app.category || "其他";
      const bucket = buckets.get(key);
      if (bucket) bucket.push(app);
      else buckets.set(key, [app]);
    }
    return CATEGORY_ORDER.filter((category) => buckets.has(category)).map((category) => ({
      category,
      apps: buckets.get(category) ?? [],
    }));
  }, [filtered]);

  const choose = async (app: InstalledApp) => {
    setBusyPath(app.path);
    try {
      if (mode === "launch") await invoke("launch_path", { path: app.path });
      else await invoke("dock_add", { path: app.path });
      await invoke("dock_close_picker");
    } catch (err) {
      console.warn("picker action failed", err);
      setBusyPath(null);
    }
  };

  const pin = async (app: InstalledApp) => {
    try {
      await invoke("dock_add", { path: app.path });
      setPinned(app.path);
      window.setTimeout(() => setPinned((current) => (current === app.path ? null : current)), 1200);
    } catch (err) {
      console.warn("dock_add failed", err);
    }
  };

  const browse = async () => {
    try {
      const selected = await openFileDialog({
        multiple: false,
        directory: false,
        title: "选择程序",
        filters: [{ name: "程序与快捷方式", extensions: ["exe", "lnk", "bat", "cmd", "url"] }],
      });
      if (typeof selected === "string") await choose({ name: selected, path: selected, category: "其他" });
    } catch (err) {
      console.warn("file dialog failed", err);
    }
  };

  return (
    <div className="picker">
      <div className="picker-head">
        <Search size={14} strokeWidth={2.2} className="picker-search-icon" />
        <input
          ref={inputRef}
          className="picker-input"
          value={query}
          placeholder={mode === "launch" ? "搜索并启动应用…" : "搜索已安装的应用…"}
          spellCheck={false}
          onChange={(event) => setQuery(event.target.value)}
        />
        <button type="button" className="picker-browse" onClick={() => void browse()}>
          浏览…
        </button>
      </div>

      <div className="picker-sections">
        {apps === null ? (
          <div className="picker-empty">正在扫描已安装的应用…</div>
        ) : filtered.length === 0 ? (
          <div className="picker-empty">没有匹配的应用</div>
        ) : (
          groups.map((group) => (
            <section className="picker-section" key={group.category}>
              <div className="picker-section-head">
                <span>{group.category}</span>
                <span className="picker-section-count">{group.apps.length}</span>
              </div>
              <div className="picker-grid">
                {group.apps.map((app) => (
                  <div className="picker-cell-wrap" key={`${app.name}|${app.path}`}>
                    <button
                      type="button"
                      className="picker-cell"
                      data-busy={busyPath === app.path}
                      title={app.path}
                      onClick={() => void choose(app)}
                    >
                      <span className="picker-cell-icon">
                        {icons[app.path] ? (
                          <img src={icons[app.path] ?? ""} alt="" draggable={false} />
                        ) : (
                          <span className="picker-icon-fallback">{app.name.slice(0, 1)}</span>
                        )}
                      </span>
                      <span className="picker-cell-name">{app.name}</span>
                    </button>
                    {mode === "launch" ? (
                      <button
                        type="button"
                        className="picker-cell-pin"
                        title="固定到 Dock"
                        aria-label="固定到 Dock"
                        data-done={pinned === app.path}
                        onClick={() => void pin(app)}
                      >
                        <Pin size={10} strokeWidth={2.4} />
                      </button>
                    ) : null}
                  </div>
                ))}
              </div>
            </section>
          ))
        )}
      </div>

      <div className="picker-foot">
        {filtered.length} 个应用 · {groups.length} 组 ·{" "}
        {mode === "launch" ? "点一下启动 · 📌 固定到 Dock · Esc 关闭" : "点一下加入 Dock · Esc 关闭"}
      </div>
    </div>
  );
}
