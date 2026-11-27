import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { Search } from "lucide-react";

interface InstalledApp {
  name: string;
  path: string;
}

/// "Add application" palette: every start-menu and desktop shortcut, searchable.
///
/// It is a separate window on purpose - the dock itself never takes focus, so a
/// search box living there could not receive typing.
export function AppPicker() {
  const [apps, setApps] = useState<InstalledApp[] | null>(null);
  const [query, setQuery] = useState("");
  const [busyPath, setBusyPath] = useState<string | null>(null);
  // Icons arrive in batches: extracting ~250 shell icons up front would stall the
  // list for seconds on first open.
  const [icons, setIcons] = useState<Record<string, string | null>>({});
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    void invoke<InstalledApp[]>("list_installed_apps")
      .then(setApps)
      .catch((err: unknown) => console.error("list_installed_apps failed", err));
    inputRef.current?.focus();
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

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") void invoke("dock_close_picker");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const filtered = useMemo(() => {
    const all = apps ?? [];
    const needle = query.trim().toLowerCase();
    if (!needle) return all;
    return all.filter((app) => app.name.toLowerCase().includes(needle));
  }, [apps, query]);

  const addApp = async (path: string) => {
    setBusyPath(path);
    try {
      await invoke("dock_add", { path });
      await invoke("dock_close_picker");
    } catch (err) {
      console.warn("dock_add failed", err);
      setBusyPath(null);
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
      if (typeof selected === "string") await addApp(selected);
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
          placeholder="搜索已安装的应用…"
          spellCheck={false}
          onChange={(event) => setQuery(event.target.value)}
        />
        <button type="button" className="picker-browse" onClick={() => void browse()}>
          浏览…
        </button>
      </div>

      <div className="picker-list">
        {apps === null ? (
          <div className="picker-empty">正在扫描已安装的应用…</div>
        ) : filtered.length === 0 ? (
          <div className="picker-empty">没有匹配的应用</div>
        ) : (
          filtered.map((app) => (
            <button
              key={`${app.name}|${app.path}`}
              type="button"
              className="picker-item"
              data-busy={busyPath === app.path}
              title={app.path}
              onClick={() => void addApp(app.path)}
            >
              <span className="picker-icon">
                {icons[app.path] ? (
                  <img src={icons[app.path] ?? ""} alt="" draggable={false} />
                ) : (
                  <span className="picker-icon-fallback">{app.name.slice(0, 1)}</span>
                )}
              </span>
              <span className="picker-name">{app.name}</span>
            </button>
          ))
        )}
      </div>

      <div className="picker-foot">{filtered.length} 个应用 · Esc 关闭</div>
    </div>
  );
}
