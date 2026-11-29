import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface SystemStatus {
  volume: number;
  muted: boolean;
  network: string;
  hasBattery: boolean;
  battery: number | null;
  charging: boolean;
  ime: string;
}

const POLL_MS = 2000;

/// The taskbar's notification area, minus the part that cannot be mirrored:
/// third-party tray icons are drawn by other processes as Windows 11 XAML islands.
/// Everything here comes from real system APIs instead.
export function SystemCorner() {
  const [status, setStatus] = useState<SystemStatus | null>(null);
  const [now, setNow] = useState(() => new Date());
  const [flash, setFlash] = useState<string | null>(null);
  const alive = useRef(true);

  const refreshStatus = useCallback(async () => {
    try {
      const next = await invoke<SystemStatus>("system_status");
      if (alive.current) setStatus(next);
    } catch (err) {
      console.warn("system_status failed", err);
    }
  }, []);

  useEffect(() => {
    alive.current = true;
    void refreshStatus();
    const id = window.setInterval(() => void refreshStatus(), POLL_MS);
    return () => {
      alive.current = false;
      window.clearInterval(id);
    };
  }, [refreshStatus]);

  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, []);

  const showFlash = (label: string) => {
    setFlash(label);
    window.setTimeout(() => setFlash((current) => (current === label ? null : current)), 700);
  };

  const apply = (next: SystemStatus | null, label?: string) => {
    if (next) setStatus(next);
    if (label) showFlash(label);
  };

  const onVolumeWheel = async (event: React.WheelEvent) => {
    event.preventDefault();
    const current = status?.volume ?? 0;
    // One notch is 4%; holding Shift takes bigger steps.
    const step = event.shiftKey ? 10 : 4;
    const next = Math.min(100, Math.max(0, current + (event.deltaY < 0 ? step : -step)));
    try {
      apply(await invoke<SystemStatus>("set_volume", { level: next }), `${next}%`);
    } catch (err) {
      console.warn("set_volume failed", err);
    }
  };

  const switchIme = async () => {
    try {
      await invoke("switch_input_method");
      // Give the IME a moment, then refresh the indicator.
      window.setTimeout(() => void refreshStatus(), 350);
    } catch (err) {
      console.warn("switch_input_method failed", err);
    }
  };

  const openNetwork = async (event: React.MouseEvent<HTMLButtonElement>) => {
    try {
      const rect = event.currentTarget.getBoundingClientRect();
      await invoke("dock_open_network", { x: Math.round(rect.left + rect.width / 2) });
    } catch (err) {
      console.warn("dock_open_network failed", err);
    }
  };

  const openCenter = async () => {
    try {
      await invoke("open_action_center");
    } catch (err) {
      console.warn("open_action_center failed", err);
    }
  };

  const onMute = async () => {
    try {
      apply(await invoke<SystemStatus>("toggle_mute"));
    } catch (err) {
      console.warn("toggle_mute failed", err);
    }
  };


  const pad = (value: number) => String(value).padStart(2, "0");
  const time = `${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
  const weekday = ["日", "一", "二", "三", "四", "五", "六"][now.getDay()];
  const date = `${now.getMonth() + 1}月${now.getDate()}日 周${weekday}`;

  return (
    <div className="dock-system">
      {flash ? <div className="dock-system-flash">{flash}</div> : null}

      {status ? (
        <button
          type="button"
          className="dock-system-ime"
          title={`输入法：${status.ime || "英"}（点击切换 Win+Space）`}
          onClick={() => void switchIme()}
        >
          {status.ime || "英"}
        </button>
      ) : null}

      <button
        type="button"
        className="dock-system-net"
        title={`${networkLabel(status?.network)}（点击打开网络面板）`}
        onClick={(event) => void openNetwork(event)}
      >
        {networkIcon(status?.network)}
      </button>

      <button
        type="button"
        className="dock-system-vol"
        title={status?.muted ? "已静音（点击取消）" : `音量 ${status?.volume ?? 0}%（滚轮调节）`}
        onClick={() => void onMute()}
        onWheel={(event) => void onVolumeWheel(event)}
      >
        {volumeIcon(status)}
      </button>

      {status?.hasBattery ? (
        <span className="dock-system-battery" title={status.charging ? "充电中" : "电池"}>
          {batteryIcon(status)}
        </span>
      ) : null}

      <button
        type="button"
        className="dock-system-bell"
        title="通知中心"
        onClick={() => void openCenter()}
      >
        <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
          <path
            d="M8 1.9a3.9 3.9 0 0 0-3.9 3.9v2.4L3 10.3h10l-1.1-2.1V5.8A3.9 3.9 0 0 0 8 1.9Z"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinejoin="round"
          />
          <path
            d="M6.3 12a1.8 1.8 0 0 0 3.4 0"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
          />
        </svg>
      </button>

      <div className="dock-system-clock" title={`${date} ${time}`}>
        <span className="dock-system-time">{time}</span>
        <span className="dock-system-date">{date}</span>
      </div>
    </div>
  );
}

function networkLabel(network?: string) {
  if (network === "wifi") return "无线网络已连接";
  if (network === "ethernet") return "有线网络已连接";
  return "未连接网络";
}

function networkIcon(network?: string) {
  if (network === "wifi") {
    return (
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="13.1" r="1.25" fill="currentColor" />
        <path
          d="M4.95 9.75a4.35 4.35 0 0 1 6.1 0"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
        />
        <path
          d="M2.5 7.05a8.1 8.1 0 0 1 11 0"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
        />
      </svg>
    );
  }
  if (network === "ethernet") {
    return (
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <rect
          x="1.6"
          y="5"
          width="12.8"
          height="7"
          rx="1.6"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
        />
        <path
          d="M4.4 9h1.6M7.2 9h1.6M10 9h1.6"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
        />
      </svg>
    );
  }
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <path
        d="M3.2 3.2 12.8 12.8"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
      />
      <path
        d="M5 9.7a4.3 4.3 0 0 1 1.9-1.2M2.6 7.1a8 8 0 0 1 3.6-2"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
      />
      <path
        d="M9.4 9.2a4.3 4.3 0 0 1 1.6.5M11.3 7.6a8 8 0 0 1 2.1 1.2"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
      />
      <circle cx="8" cy="13.1" r="1.25" fill="currentColor" />
    </svg>
  );
}

function volumeIcon(status: SystemStatus | null) {
  const muted = status?.muted ?? false;
  const level = status?.volume ?? 0;
  const waves = muted ? 0 : level > 66 ? 2 : level > 5 ? 1 : 0;
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M2.2 6h2.2L7.6 3.4v9.2L4.4 10H2.2z" fill="currentColor" />
      {muted ? (
        <path
          d="M10 6.2 13.4 9.6M13.4 6.2 10 9.6"
          stroke="currentColor"
          strokeWidth="1.4"
          strokeLinecap="round"
        />
      ) : (
        <>
          {waves >= 1 ? (
            <path
              d="M9.4 6.2a2.6 2.6 0 0 1 0 3.6"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinecap="round"
            />
          ) : null}
          {waves >= 2 ? (
            <path
              d="M11.3 4.4a5.2 5.2 0 0 1 0 7.2"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinecap="round"
            />
          ) : null}
        </>
      )}
    </svg>
  );
}

function batteryIcon(status: SystemStatus) {
  const level = status.battery ?? 0;
  const width = Math.max(1.5, (level / 100) * 9);
  return (
    <svg width="18" height="12" viewBox="0 0 18 12" aria-hidden="true">
      <rect
        x="0.7"
        y="1.2"
        width="14"
        height="9.6"
        rx="2"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.2"
      />
      <rect x="2.2" y="2.7" width={width} height="6.6" rx="1" fill="currentColor" />
      <rect x="15.6" y="4.2" width="1.6" height="3.6" rx="0.8" fill="currentColor" />
    </svg>
  );
}
