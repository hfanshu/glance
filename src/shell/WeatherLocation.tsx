import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { LocateFixed, Search } from "lucide-react";

interface Place {
  name: string;
  admin1?: string;
  country?: string;
  latitude: number;
  longitude: number;
}

interface WeatherLocationProps {
  options: Record<string, unknown>;
  onPatch: (patch: Record<string, unknown>) => void;
}

const GEOCODE_URL = "https://geocoding-api.open-meteo.com/v1/search";

/// Region picker for the weather widget.
///
/// Two ways in: search a city through Open-Meteo's geocoder (works offline of any
/// account, key-free), or ask the OS where we are. The OS path can fail on a
/// desktop with location services off, so its error is shown rather than hidden.
export function WeatherLocation({ options, onPatch }: WeatherLocationProps) {
  const city = typeof options.city === "string" ? options.city : "上海";
  const [query, setQuery] = useState("");
  const [places, setPlaces] = useState<Place[]>([]);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const latestQuery = useRef("");

  useEffect(() => {
    const term = query.trim();
    latestQuery.current = term;
    if (term.length === 0) {
      setPlaces([]);
      setNote(null);
      return;
    }

    const timer = window.setTimeout(async () => {
      try {
        setBusy(true);
        const url = `${GEOCODE_URL}?name=${encodeURIComponent(term)}&count=6&language=zh&format=json`;
        const response = await fetch(url);
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const payload = (await response.json()) as { results?: Place[] };
        if (latestQuery.current !== term) return;
        const found = payload.results ?? [];
        setPlaces(found);
        setNote(found.length === 0 ? "没有找到这个地名" : null);
      } catch (err) {
        if (latestQuery.current !== term) return;
        setPlaces([]);
        setNote(err instanceof Error ? `搜索失败：${err.message}` : "搜索失败");
      } finally {
        setBusy(false);
      }
    }, 350);

    return () => window.clearTimeout(timer);
  }, [query]);

  const pick = (place: Place) => {
    const label = place.admin1 ? `${place.name}` : place.name;
    onPatch({
      options: { ...options, city: label, lat: place.latitude, lon: place.longitude },
    });
    setQuery("");
    setPlaces([]);
    setNote(`已切换到 ${label}`);
  };

  const locate = async () => {
    try {
      setBusy(true);
      setNote("正在向系统请求位置…");
      const coords = await invoke<[number, number]>("detect_location");
      const [lat, lon] = coords;
      onPatch({ options: { ...options, city: "当前位置", lat, lon } });
      setNote("已使用系统定位");
    } catch (err) {
      setNote(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const subtitle = useMemo(() => {
    const lat = Number(options.lat);
    const lon = Number(options.lon);
    if (!Number.isFinite(lat) || !Number.isFinite(lon)) return "默认坐标";
    return `${lat.toFixed(2)}, ${lon.toFixed(2)}`;
  }, [options.lat, options.lon]);

  return (
    <>
      <div className="widget-menu-row">
        <span className="widget-menu-label">地区</span>
        <div className="weather-loc-current">
          <span>{city}</span>
          <span className="weather-loc-coords">{subtitle}</span>
        </div>
      </div>

      <div className="weather-loc-actions">
        <span className="weather-loc-input">
          <Search size={11} strokeWidth={2.2} />
          <input
            value={query}
            placeholder="搜索城市…"
            spellCheck={false}
            onChange={(event) => setQuery(event.target.value)}
          />
        </span>
        <button
          type="button"
          className="weather-loc-locate"
          disabled={busy}
          title="使用系统定位"
          onClick={() => void locate()}
        >
          <LocateFixed size={11} strokeWidth={2.2} />
          定位
        </button>
      </div>

      {places.length > 0 ? (
        <div className="weather-loc-results">
          {places.map((place) => (
            <button
              key={`${place.latitude},${place.longitude}`}
              type="button"
              className="weather-loc-result"
              onClick={() => pick(place)}
            >
              <span>{place.name}</span>
              <span className="weather-loc-hint">
                {[place.admin1, place.country].filter(Boolean).join(" · ")}
              </span>
            </button>
          ))}
        </div>
      ) : null}

      {note ? <div className="weather-loc-note">{note}</div> : null}
    </>
  );
}
