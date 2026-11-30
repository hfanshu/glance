import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface SystemStatus {
  volume: number;
  muted: boolean;
  network: "wifi" | "ethernet" | "offline";
  hasBattery: boolean;
  battery: number | null;
  charging: boolean;
  ime: string;
}

interface ForegroundApp {
  title: string;
  app: string;
}

const POLL_MS = 2000;

/// macOS-style menu bar: apple menu, the foreground app's name, and status items
/// with the clock at the right end.
export function MenuBar() {
  const [status, setStatus] = useState<SystemStatus | null>(null);
  const [front, setFront] = useState<ForegroundApp | null>(null);
  const [now, setNow] = useState(() => new Date());
  const [menuOpen, setMenuOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  const setMenu = useCallback((open: boolean) => {
    setMenuOpen(open);
    void invoke("menubar_set_open", { open });
  }, []);

  useEffect(() => {
    const tick = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(tick);
  }, []);

  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const [nextStatus, nextFront] = await Promise.all([
          invoke<SystemStatus>("system_status"),
          invoke<ForegroundApp>("menubar_foreground"),
        ]);
        if (!alive) return;
        setStatus(nextStatus);
        // Our own windows never own the "front" app in the macOS sense.
        const name = (nextFront.app || "").toLowerCase();
        if (name && name !== "glance") {
          setFront({ title: nextFront.title, app: nextFront.app });
        }
      } catch (err) {
        console.warn("menubar poll failed", err);
      }
    };
    void poll();
    const id = window.setInterval(() => void poll(), POLL_MS);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  // The window never takes focus, so dismissal is driven by pointer and clicks.
  useEffect(() => {
    const onDown = (event: PointerEvent) => {
      if (!menuOpen) return;
      const target = event.target as HTMLElement | null;
      if (target && target.closest(".mb-menu, .mb-apple")) return;
      setMenu(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenu(false);
    };
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [menuOpen, setMenu]);

  const pad = (value: number) => String(value).padStart(2, "0");
  const time = `${pad(now.getHours())}:${pad(now.getMinutes())}`;
  const weekday = ["日", "一", "二", "三", "四", "五", "六"][now.getDay()];
  const date = `${now.getMonth() + 1}月${now.getDate()}日 周${weekday}`;

  const run = (command: string, args?: Record<string, unknown>) => {
    setMenu(false);
    void invoke(command, args);
  };

  return (
    <div className="mb" ref={rootRef}>
      <div className="mb-bar">
        <button
          type="button"
          className="mb-apple"
          data-open={menuOpen}
          title="Glance"
          onClick={() => setMenu(!menuOpen)}
        >
          <svg width="13" height="15" viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M16.4 12.7c0-2.2 1.8-3.3 1.9-3.3-1-1.5-2.6-1.7-3.2-1.7-1.4-.1-2.7.8-3.4.8-.7 0-1.8-.8-3-.8-1.5 0-3 .9-3.8 2.2-1.6 2.8-.4 6.9 1.2 9.1.8 1.1 1.7 2.3 2.9 2.3 1.1 0 1.5-.7 2.9-.7 1.3 0 1.7.7 2.9.7 1.2 0 2-1.1 2.8-2.2.9-1.3 1.3-2.6 1.3-2.7-.1 0-2.4-.9-2.5-3.7z"
              fill="currentColor"
            />
            <path
              d="M14.1 6.1c.6-.7 1-1.7.9-2.7-.9 0-1.9.6-2.5 1.3-.6.6-1 1.6-.9 2.6 1 .1 2-.5 2.5-1.2z"
              fill="currentColor"
            />
          </svg>
        </button>

        <span className="mb-appname">{displayName(front?.app)}</span>

        {menuOpen ? (
          <div className="mb-menu">
            <button type="button" className="mb-item" onClick={() => run("set_mode", { mode: "edit" })}>
              编辑模式
            </button>
            <div className="mb-sep" />
            <button
              type="button"
              className="mb-item"
              onClick={() => {
                setMenu(false);
                void invoke("open_network_flyout");
              }}
            >
              网络设置…
            </button>
            <button
              type="button"
              className="mb-item"
              onClick={() => {
                setMenu(false);
                void invoke("open_action_center");
              }}
            >
              通知中心
            </button>
            <div className="mb-sep" />
            <button type="button" className="mb-item" onClick={() => run("quit")}>
              退出 Glance
            </button>
          </div>
        ) : null}

        <div className="mb-right">
          <button
            type="button"
            className="mb-item-status"
            title="切换输入法（Win+Space）"
            onClick={() => void invoke("switch_input_method")}
          >
            {status?.ime || "中"}
          </button>
          <button
            type="button"
            className="mb-item-status"
            title={`${networkLabel(status?.network)}（点击打开网络面板）`}
            onClick={(event) => {
              const rect = event.currentTarget.getBoundingClientRect();
              void invoke("dock_open_network", {
                x: Math.round(rect.left + rect.width / 2),
                fromBar: true,
              });
            }}
          >
            {networkIcon(status?.network)}
          </button>
          <button
            type="button"
            className="mb-item-status"
            title={`音量 ${status?.volume ?? 0}%（点击静音）`}
            onClick={() => void invoke("toggle_mute")}
          >
            {volumeIcon(status?.muted, status?.volume ?? 0)}
          </button>
          {status?.hasBattery && status.battery != null ? (
            <span className="mb-item-status" title={`电池 ${Math.round(status.battery)}%`}>
              {Math.round(status.battery)}%
            </span>
          ) : null}
          <button
            type="button"
            className="mb-item-status"
            title="通知中心"
            onClick={() => void invoke("open_action_center")}
          >
            <svg width="13" height="13" viewBox="0 0 16 16" aria-hidden="true">
              <path
                d="M8 2.2a3.6 3.6 0 0 0-3.6 3.6v2.1L3.2 10h9.6l-1.2-2.1V5.8A3.6 3.6 0 0 0 8 2.2Z"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.4"
                strokeLinejoin="round"
              />
              <path d="M6.5 11.6a1.6 1.6 0 0 0 3 0" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
            </svg>
          </button>
          <span className="mb-clock">
            {date} {time}
          </span>
        </div>
      </div>
    </div>
  );
}

/// "explorer" -> "资源管理器", anything else gets its first letter capitalised.
function displayName(app?: string) {
  if (!app) return "Glance";
  const lower = app.toLowerCase();
  if (lower === "explorer") return "资源管理器";
  if (lower === "glance") return "Glance";
  return app.charAt(0).toUpperCase() + app.slice(1);
}

function networkLabel(network?: string) {
  if (network === "wifi") return "无线局域网";
  if (network === "ethernet") return "有线网络";
  return "网络未连接";
}

function networkIcon(network?: string) {
  if (network === "offline" || network === undefined) {
    return (
      <svg width="13" height="13" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M2 10.5a8.5 8.5 0 0 1 12 0" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
        <path d="M4 12.4a5.6 5.6 0 0 1 8 0" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" opacity="0.4" />
      </svg>
    );
  }
  if (network === "ethernet") {
    return (
      <svg width="13" height="13" viewBox="0 0 16 16" aria-hidden="true">
        <rect x="3" y="5" width="10" height="6" rx="2" fill="none" stroke="currentColor" strokeWidth="1.5" />
        <path d="M6 8h4" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
      </svg>
    );
  }
  return (
    <svg width="13" height="13" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M3 6.4a8 8 0 0 1 10 0" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
      <path d="M5 8.9a4.6 4.6 0 0 1 6 0" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
      <circle cx="8" cy="11.7" r="1.1" fill="currentColor" />
    </svg>
  );
}

function volumeIcon(muted: boolean | undefined, volume: number) {
  if (muted || volume === 0) {
    return (
      <svg width="13" height="13" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M7 4.6 4.2 6.8H2v2.4h2.2L7 11.4z" fill="currentColor" />
        <path d="M9.5 6.4 12.5 9.6M12.5 6.4 9.5 9.6" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
      </svg>
    );
  }
  return (
    <svg width="13" height="13" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M7 4.6 4.2 6.8H2v2.4h2.2L7 11.4z" fill="currentColor" />
      <path d="M9.4 5.9a3 3 0 0 1 0 4.2" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
      {volume > 55 ? (
        <path d="M11.3 4.2a5.5 5.5 0 0 1 0 7.6" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
      ) : null}
    </svg>
  );
}
