import { useEffect, useState } from "react";

/** Re-renders on an interval. 1 Hz is enough for a clock; pass a larger tick
 *  for widgets that only show the date. */
export function useNow(intervalMs = 1000): Date {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), intervalMs);
    return () => window.clearInterval(id);
  }, [intervalMs]);

  return now;
}

/**
 * Time source for widgets that show minutes (or just a date).
 *
 * `precise` keeps a 1 Hz tick for a seconds display; otherwise it wakes exactly
 * once per minute. That matters more than it looks: every update repaints the
 * whole transparent window, and DWM has to recomposite it, so a per-second tick
 * costs ~0.8% CPU whereas a per-minute tick costs nothing measurable.
 */
export function useTime(precise: boolean): Date {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    if (precise) {
      const id = window.setInterval(() => setNow(new Date()), 1000);
      return () => window.clearInterval(id);
    }

    let timer = 0;
    const schedule = () => {
      // Wake just after the next whole minute, then re-arm.
      const delay = 60_000 - (Date.now() % 60_000) + 25;
      timer = window.setTimeout(() => {
        setNow(new Date());
        schedule();
      }, delay);
    };
    schedule();
    return () => window.clearTimeout(timer);
  }, [precise]);

  return now;
}
