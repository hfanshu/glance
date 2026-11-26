import { format } from "date-fns";

import type { WidgetProps } from "../registry";
import { useTime } from "../../lib/useNow";

const WEEKDAY = ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"];

/// `tabular-nums` keeps the digits from shifting as the seconds tick
/// (docs/04 pitfall #14).
///
/// Seconds are off by default: a 1 Hz repaint of a transparent window makes DWM
/// recomposite it, which measured at ~0.8% CPU per window. Enable with the
/// `showSeconds` widget option.
export function ClockWidget({ size, options }: WidgetProps) {
  const showSeconds = options?.showSeconds === true;
  const now = useTime(showSeconds);

  const hours = String(now.getHours()).padStart(2, "0");
  const minutes = String(now.getMinutes()).padStart(2, "0");
  const seconds = String(now.getSeconds()).padStart(2, "0");
  const date = format(now, "M月d日");
  const weekday = WEEKDAY[now.getDay()];

  if (size === "sm") {
    return (
      <div className="flex h-full flex-col justify-between">
        <div className="tnum font-display text-[42px] leading-none font-semibold tracking-[-0.03em]">
          {hours}
          <span style={{ opacity: 0.22 }}>:</span>
          {minutes}
        </div>
        <div className="flex items-end justify-between">
          <div className="text-[12.5px] font-medium" style={{ color: "var(--fg-dim)" }}>
            {date} {weekday}
          </div>
          {showSeconds ? (
            <div className="tnum text-[10.5px]" style={{ color: "var(--fg-faint)" }}>
              {seconds}
            </div>
          ) : null}
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col justify-between">
      <div className="flex items-start justify-between">
        <span className="caps">现在</span>
        {showSeconds ? (
          <span className="tnum text-[10.5px] tabular-nums" style={{ color: "var(--fg-faint)" }}>
            {seconds}
          </span>
        ) : null}
      </div>

      <div className="flex items-end justify-between gap-3">
        <div className="tnum font-display text-[54px] leading-[0.9] font-semibold tracking-[-0.035em]">
          {hours}
          <span style={{ opacity: 0.2 }}>:</span>
          {minutes}
        </div>
        <div className="pb-[3px] text-right leading-tight">
          <div className="text-[13px] font-medium">{date}</div>
          <div className="text-[12px]" style={{ color: "var(--fg-dim)" }}>
            {weekday}
          </div>
        </div>
      </div>
    </div>
  );
}
