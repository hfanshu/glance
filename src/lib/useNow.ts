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
