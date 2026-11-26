interface SparkProps {
  values: number[];
  color: string;
  max?: number;
}

/// Fills the given box with a sparkline. `preserveAspectRatio="none"` lets the
/// series stretch to any card width; `non-scaling-stroke` keeps the line crisp.
export function Spark({ values, color, max = 100 }: SparkProps) {
  const width = 100;
  const height = 32;
  const points = values.length
    ? values
        .map((value, index) => {
          const x = values.length === 1 ? width : (index / (values.length - 1)) * width;
          const clamped = Math.max(0, Math.min(value, max));
          const y = height - (clamped / max) * height;
          return `${x.toFixed(2)},${y.toFixed(2)}`;
        })
        .join(" ")
    : `0,${height} ${width},${height}`;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      className="h-full w-full overflow-visible"
      aria-hidden="true"
    >
      <polyline
        points={points}
        fill="none"
        stroke={color}
        strokeWidth={1.5}
        strokeLinecap="round"
        strokeLinejoin="round"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
}
