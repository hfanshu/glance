import { useEffect, useState } from "react";
import {
  Cloud,
  CloudFog,
  CloudLightning,
  CloudRain,
  CloudSnow,
  CloudSun,
  Sun,
  type LucideIcon,
} from "lucide-react";

import type { WidgetProps } from "../registry";

/// Open-Meteo is key-free and CORS-friendly, and it is the only origin the CSP
/// allows. Weather runs in the WebView for M0; it moves into `services/weather.rs`
/// with caching and backoff in M2 (docs/05 T-206).
const FORECAST_URL = "https://api.open-meteo.com/v1/forecast";
const REFRESH_MS = 30 * 60 * 1000;

const DEFAULT_LOCATION = { lat: 31.2304, lon: 121.4737, city: "上海" };

interface WeatherData {
  temp: number;
  code: number;
  high: number;
  low: number;
  city: string;
  stale: boolean;
}

interface OpenMeteoResponse {
  current?: { temperature_2m?: number; weather_code?: number };
  daily?: { temperature_2m_max?: number[]; temperature_2m_min?: number[] };
}

interface Condition {
  label: string;
  Icon: LucideIcon;
}

const CONDITIONS: Array<[number[], Condition]> = [
  [[0], { label: "晴", Icon: Sun }],
  [[1], { label: "大部晴", Icon: CloudSun }],
  [[2], { label: "多云", Icon: CloudSun }],
  [[3], { label: "阴", Icon: Cloud }],
  [[45, 48], { label: "雾", Icon: CloudFog }],
  [[51, 53, 55, 56, 57], { label: "毛毛雨", Icon: CloudRain }],
  [[61, 63, 65, 66, 67], { label: "雨", Icon: CloudRain }],
  [[71, 73, 75, 77], { label: "雪", Icon: CloudSnow }],
  [[80, 81, 82], { label: "阵雨", Icon: CloudRain }],
  [[85, 86], { label: "阵雪", Icon: CloudSnow }],
  [[95, 96, 99], { label: "雷阵雨", Icon: CloudLightning }],
];

function describe(code: number): Condition {
  for (const [codes, condition] of CONDITIONS) {
    if (codes.includes(code)) return condition;
  }
  return { label: "未知", Icon: Cloud };
}

function readLocation(options: Record<string, unknown> | null) {
  const lat = Number(options?.lat);
  const lon = Number(options?.lon);
  const city = typeof options?.city === "string" ? options.city : DEFAULT_LOCATION.city;
  return {
    lat: Number.isFinite(lat) && lat !== 0 ? lat : DEFAULT_LOCATION.lat,
    lon: Number.isFinite(lon) && lon !== 0 ? lon : DEFAULT_LOCATION.lon,
    city,
  };
}

export function WeatherWidget({ size, options }: WidgetProps) {
  const location = readLocation(options);
  const [data, setData] = useState<WeatherData | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let disposed = false;

    const load = async () => {
      const url =
        `${FORECAST_URL}?latitude=${location.lat}&longitude=${location.lon}` +
        "&current=temperature_2m,weather_code" +
        "&daily=temperature_2m_max,temperature_2m_min" +
        "&timezone=auto&forecast_days=1";

      try {
        const response = await fetch(url);
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const payload = (await response.json()) as OpenMeteoResponse;
        const temp = payload.current?.temperature_2m;
        if (typeof temp !== "number") throw new Error("no temperature in payload");

        if (disposed) return;
        setData({
          temp,
          code: payload.current?.weather_code ?? 0,
          high: payload.daily?.temperature_2m_max?.[0] ?? temp,
          low: payload.daily?.temperature_2m_min?.[0] ?? temp,
          city: location.city,
          stale: false,
        });
        setFailed(false);
      } catch (err) {
        if (disposed) return;
        console.warn("weather fetch failed", err);
        setFailed(true);
        // Keep the last good reading on screen, flagged as stale.
        setData((previous) => (previous ? { ...previous, stale: true } : previous));
      }
    };

    void load();
    const timer = window.setInterval(() => void load(), REFRESH_MS);
    return () => {
      disposed = true;
      window.clearInterval(timer);
    };
  }, [location.lat, location.lon, location.city]);

  const condition = data ? describe(data.code) : { label: failed ? "离线" : "…", Icon: Cloud };
  const Icon = condition.Icon;

  if (size === "sm") {
    return (
      <div className="flex h-full flex-col justify-between">
        <div className="flex items-start justify-between">
          <span className="caps">{data?.city ?? location.city}</span>
          {data?.stale ? (
            <span className="text-[9.5px]" style={{ color: "var(--fg-faint)" }}>
              旧数据
            </span>
          ) : null}
        </div>

        <div className="tnum font-display text-[44px] leading-none font-semibold tracking-[-0.04em]">
          {data ? Math.round(data.temp) : "—"}
          <span className="text-[24px] font-normal" style={{ color: "var(--fg-dim)" }}>
            °
          </span>
        </div>

        <div className="flex items-center justify-between">
          <div className="flex items-center gap-1.5">
            <Icon size={14} strokeWidth={1.8} />
            <span className="text-[12px]" style={{ color: "var(--fg-dim)" }}>
              {condition.label}
            </span>
          </div>
          {data ? (
            <span className="tnum text-[10.5px]" style={{ color: "var(--fg-faint)" }}>
              {Math.round(data.high)}° / {Math.round(data.low)}°
            </span>
          ) : null}
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col justify-between">
      <div className="flex items-baseline justify-between">
        <span className="caps">天气 · {data?.city ?? location.city}</span>
        {data?.stale ? (
          <span className="text-[9.5px]" style={{ color: "var(--fg-faint)" }}>
            旧数据
          </span>
        ) : null}
      </div>

      <div className="flex items-end justify-between">
        <div className="tnum font-display text-[52px] leading-[0.9] font-semibold tracking-[-0.04em]">
          {data ? Math.round(data.temp) : "—"}
          <span className="text-[26px] font-normal" style={{ color: "var(--fg-dim)" }}>
            °
          </span>
        </div>
        <div className="pb-1 text-right">
          <div className="flex items-center justify-end gap-1.5">
            <Icon size={15} strokeWidth={1.8} />
            <span className="text-[12.5px]">{condition.label}</span>
          </div>
          {data ? (
            <div className="tnum mt-0.5 text-[11px]" style={{ color: "var(--fg-dim)" }}>
              最高 {Math.round(data.high)}° · 最低 {Math.round(data.low)}°
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}
