import type { WidgetProps } from "../registry";
import { useShellStore } from "../../lib/store";
import { Spark } from "./Spark";

const GB = 1024 * 1024 * 1024;

function bytesToGb(bytes: number): string {
  return (bytes / GB).toFixed(1);
}

/// Reads the 1 Hz telemetry snapshot. The ring buffer lives in Rust, so history
/// is available on the very first frame after a restart.
export function SysMonWidget({ size }: WidgetProps) {
  const telemetry = useShellStore((state) => state.telemetry);

  const cpu = telemetry?.cpu ?? 0;
  const memPercent = telemetry?.memPercent ?? 0;
  const memUsed = telemetry ? bytesToGb(telemetry.memUsed) : "—";
  const memTotal = telemetry ? bytesToGb(telemetry.memTotal) : "—";

  if (size === "sm") {
    return (
      <div className="flex h-full flex-col justify-between">
        <span className="caps">系统</span>
        <div className="space-y-1">
          <div className="flex items-baseline justify-between">
            <span className="text-[11.5px]" style={{ color: "var(--fg-dim)" }}>
              CPU
            </span>
            <span className="tnum text-[15px] font-semibold">{cpu.toFixed(0)}%</span>
          </div>
          <div className="flex items-baseline justify-between">
            <span className="text-[11.5px]" style={{ color: "var(--fg-dim)" }}>
              内存
            </span>
            <span className="tnum text-[15px] font-semibold">{memPercent.toFixed(0)}%</span>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col justify-between">
      <div className="flex items-baseline justify-between">
        <span className="caps">系统状态</span>
        <span className="tnum text-[10.5px]" style={{ color: "var(--fg-faint)" }}>
          {memUsed} / {memTotal} GB
        </span>
      </div>

      <Metric label="CPU" value={cpu} series={telemetry?.cpuSeries ?? []} />
      <Metric label="内存" value={memPercent} series={telemetry?.memSeries ?? []} />
    </div>
  );
}

interface MetricProps {
  label: string;
  value: number;
  series: number[];
}

function Metric({ label, value, series }: MetricProps) {
  return (
    <div>
      <div className="flex items-baseline justify-between">
        <span className="text-[12px] font-medium">{label}</span>
        <span className="tnum text-[12px] font-semibold">{value.toFixed(0)}%</span>
      </div>
      <div className="mt-[3px] h-[17px] border-b border-dashed" style={{ borderColor: "var(--hairline)" }}>
        <Spark values={series} color="var(--accent)" />
      </div>
    </div>
  );
}
