import { Lock } from "lucide-react";

import type { WidgetConfig, WidgetSize } from "../lib/ipc";
import { WeatherLocation } from "./WeatherLocation";

interface WidgetMenuProps {
  widget: WidgetConfig;
  onPatch: (patch: Record<string, unknown>) => void;
  onClose: () => void;
}

const SIZES: Array<{ value: WidgetSize; label: string }> = [
  { value: "sm", label: "小" },
  { value: "md", label: "中" },
  { value: "lg", label: "大" },
];

/// Per-widget options, opened from the "..." button in edit mode.
///
/// The panel lives inside the card on purpose: the card clips to its rounded
/// corners, so a popover anchored outside would need a second native window.
export function WidgetMenu({ widget, onPatch, onClose }: WidgetMenuProps) {
  const options = (widget.options ?? {}) as Record<string, unknown>;
  const showSeconds = options.showSeconds === true;

  return (
    <>
      <div className="widget-menu-backdrop" onClick={onClose} />
      <div className="widget-menu" role="dialog" aria-label="小组件选项">
        <div className="widget-menu-row">
          <span className="widget-menu-label">尺寸</span>
          <div className="widget-menu-segments">
            {SIZES.map((size) => (
              <button
                key={size.value}
                type="button"
                className="widget-menu-segment"
                data-active={widget.size === size.value}
                onClick={() => onPatch({ size: size.value })}
              >
                {size.label}
              </button>
            ))}
          </div>
        </div>

        {widget.kind === "weather" ? (
          <WeatherLocation options={options} onPatch={onPatch} />
        ) : null}

        {widget.kind === "clock" ? (
          <div className="widget-menu-row">
            <span className="widget-menu-label">显示秒数</span>
            <button
              type="button"
              className="widget-menu-switch"
              data-on={showSeconds}
              aria-pressed={showSeconds}
              onClick={() => onPatch({ options: { ...options, showSeconds: !showSeconds } })}
            >
              <span className="widget-menu-knob" />
            </button>
          </div>
        ) : null}

        <div className="widget-menu-row">
          <span className="widget-menu-label">
            <Lock size={11} strokeWidth={2.2} />
            锁定位置
          </span>
          <button
            type="button"
            className="widget-menu-switch"
            data-on={widget.locked}
            aria-pressed={widget.locked}
            onClick={() => onPatch({ locked: !widget.locked })}
          >
            <span className="widget-menu-knob" />
          </button>
        </div>

        <p className="widget-menu-hint">
          {widget.locked ? "已锁定：不会被拖动" : "可拖动：按住顶部横条移动"}
        </p>
      </div>
    </>
  );
}
