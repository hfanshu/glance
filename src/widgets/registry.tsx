import type { ComponentType } from "react";

import type { WidgetSize } from "../lib/ipc";
import { ClockWidget } from "./Clock/ClockWidget";
import { CalendarWidget } from "./Calendar/CalendarWidget";
import { SysMonWidget } from "./SysMon/SysMonWidget";
import { WeatherWidget } from "./Weather/WeatherWidget";

export interface WidgetProps {
  id: string;
  size: WidgetSize;
  options: Record<string, unknown> | null;
}

export interface WidgetEntry {
  title: string;
  Component: ComponentType<WidgetProps>;
}

export const widgetRegistry: Record<string, WidgetEntry> = {
  clock: { title: "时钟", Component: ClockWidget },
  calendar: { title: "日历", Component: CalendarWidget },
  sysmon: { title: "系统", Component: SysMonWidget },
  weather: { title: "天气", Component: WeatherWidget },
};
