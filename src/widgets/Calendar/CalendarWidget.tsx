import {
  addDays,
  eachDayOfInterval,
  endOfMonth,
  endOfWeek,
  format,
  isSameMonth,
  isToday,
  startOfMonth,
  startOfWeek,
} from "date-fns";

import type { WidgetProps } from "../registry";
import { useTime } from "../../lib/useNow";

const WEEKDAYS = ["一", "二", "三", "四", "五", "六", "日"];
const GRID_CELLS = 42; // six rows, so the card never reflows between months

export function CalendarWidget({ size }: WidgetProps) {
  const now = useTime(false);

  if (size !== "lg") return <CompactCalendar size={size} />;

  const monthStart = startOfMonth(now);
  const gridStart = startOfWeek(monthStart, { weekStartsOn: 1 });
  const gridEnd = endOfWeek(endOfMonth(now), { weekStartsOn: 1 });

  const cells = eachDayOfInterval({ start: gridStart, end: gridEnd });
  while (cells.length < GRID_CELLS) {
    cells.push(addDays(cells[cells.length - 1], 1));
  }

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-baseline justify-between">
        <div className="text-[15px] font-semibold tracking-[-0.01em]">{format(now, "yyyy年M月")}</div>
        <div className="text-[11px]" style={{ color: "var(--fg-dim)" }}>
          第 {format(now, "w")} 周
        </div>
      </div>

      <div className="mt-3 grid grid-cols-7 gap-y-[3px] text-center">
        {WEEKDAYS.map((day) => (
          <div key={day} className="text-[10.5px] font-medium" style={{ color: "var(--fg-faint)" }}>
            {day}
          </div>
        ))}

        {cells.map((day) => {
          const outside = !isSameMonth(day, now);
          const today = isToday(day);
          return (
            <div key={day.toISOString()} className="flex h-[30px] items-center justify-center">
              <span
                className="tnum flex h-[26px] w-[26px] items-center justify-center rounded-full text-[12px]"
                style={
                  today
                    ? { background: "var(--accent)", color: "#fff", fontWeight: 600 }
                    : {
                        color: outside ? "var(--fg-faint)" : "var(--fg)",
                        opacity: outside ? 0.7 : 1,
                      }
                }
              >
                {format(day, "d")}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}

/// Calendar in a 180px-tall card: the month plus today, no grid.
function CompactCalendar({ size }: { size: WidgetProps["size"] }) {
  const now = useTime(false);
  const big = size === "md";

  return (
    <div className="flex h-full flex-col justify-between">
      <div className="flex items-baseline justify-between">
        <span className="caps">{format(now, "M月")}</span>
        <span className="text-[11px]" style={{ color: "var(--fg-faint)" }}>
          {format(now, "yyyy")}
        </span>
      </div>

      <div className="flex items-end gap-3">
        <div
          className="tnum font-display leading-none font-semibold tracking-[-0.03em]"
          style={{ fontSize: big ? 54 : 40 }}
        >
          {format(now, "d")}
        </div>
        <div className="pb-[4px] text-[12px] leading-tight">
          <div style={{ color: "var(--fg-dim)" }}>{format(now, "EEEE")}</div>
          <div className="tnum text-[10.5px]" style={{ color: "var(--fg-faint)" }}>
            第 {format(now, "w")} 周
          </div>
        </div>
      </div>
    </div>
  );
}
