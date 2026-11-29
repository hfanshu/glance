import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Lock, RefreshCw, Settings } from "lucide-react";

interface WifiNetwork {
  ssid: string;
  signal: number;
  secured: boolean;
  connected: boolean;
  saved: boolean;
}

interface NetworkState {
  wifiAvailable: boolean;
  networks: WifiNetwork[];
}

/// The dock's own Wi-Fi panel: the Windows flyout belongs to Explorer and always
/// opens in the screen corner, so this is drawn next to the icon instead.
export function NetworkPanel() {
  const [state, setState] = useState<NetworkState | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const scan = useCallback(async () => {
    try {
      setState(await invoke<NetworkState>("network_scan"));
    } catch (err) {
      console.warn("network_scan failed", err);
    }
  }, []);

  useEffect(() => {
    void scan();
    const id = window.setInterval(() => void scan(), 5000);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") void invoke("dock_close_network");
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("keydown", onKey);
    };
  }, [scan]);

  const connect = async (network: WifiNetwork) => {
    if (!network.saved) {
      setError(`「${network.ssid}」没有保存的密码，请在系统设置里连接一次`);
      return;
    }
    setBusy(network.ssid);
    setError(null);
    try {
      await invoke("network_connect", { ssid: network.ssid });
      // Give the adapter a moment to associate before rescanning.
      window.setTimeout(() => void scan(), 1500);
    } catch (err) {
      setError(String(err));
    } finally {
      window.setTimeout(() => setBusy(null), 1500);
    }
  };

  const current = state?.networks.find((network) => network.connected);

  return (
    <div className="net-panel">
      <div className="net-head">
        <span className="net-title">网络</span>
        <button type="button" className="net-icon-button" title="重新扫描" onClick={() => void scan()}>
          <RefreshCw size={13} strokeWidth={2.2} />
        </button>
      </div>

      <div className="net-current">
        {state === null
          ? "正在扫描…"
          : !state.wifiAvailable
            ? "未检测到无线网卡"
            : current
              ? `已连接 ${current.ssid}`
              : "未连接 Wi-Fi"}
      </div>

      <div className="net-list">
        {state?.networks.map((network) => (
          <button
            type="button"
            key={network.ssid}
            className="net-row"
            data-connected={network.connected}
            data-busy={busy === network.ssid}
            title={network.saved ? "点击连接" : "需要先在系统设置中连接一次"}
            onClick={() => void connect(network)}
          >
            <span className="net-signal" aria-hidden="true">
              {signalBars(network.signal)}
            </span>
            <span className="net-ssid">{network.ssid}</span>
            {network.secured ? <Lock size={11} strokeWidth={2.2} className="net-lock" /> : null}
            {network.connected ? <span className="net-badge">已连接</span> : null}
          </button>
        ))}
        {state && state.networks.length === 0 ? (
          <div className="net-empty">没有扫描到网络</div>
        ) : null}
      </div>

      {error ? <div className="net-error">{error}</div> : null}

      <button
        type="button"
        className="net-more"
        onClick={() => {
          void invoke("open_network_flyout");
          void invoke("dock_close_network");
        }}
      >
        <Settings size={12} strokeWidth={2.2} />
        更多网络设置
      </button>
    </div>
  );
}

function signalBars(quality: number) {
  const level = quality >= 75 ? 4 : quality >= 50 ? 3 : quality >= 25 ? 2 : 1;
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
      {[0, 1, 2, 3].map((index) => (
        <rect
          key={index}
          x={1 + index * 3.2}
          y={9 - index * 2.4}
          width="2.1"
          height={4.4 + index * 2.4}
          rx="0.8"
          fill="currentColor"
          opacity={index < level ? 1 : 0.22}
        />
      ))}
    </svg>
  );
}
