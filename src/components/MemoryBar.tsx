export interface MemorySegment {
  id: string;
  label: string;
  bytes: number;
  className: string;
}

interface MemoryBarProps {
  title: string;
  // Used amount, highlighted before the caption
  used: string;
  caption: string;
  budgetBytes: number;
  segments: MemorySegment[];
  // Free or over-budget amount, shown last in the legend
  remainder: { label: string; over: boolean };
  // Optional reference line inside the bar, e.g. RAM available right now
  marker?: { bytes: number; label: string };
}

export function MemoryBar({
  title,
  used,
  caption,
  budgetBytes,
  segments,
  remainder,
  marker,
}: MemoryBarProps) {
  const total = segments.reduce((sum, segment) => sum + segment.bytes, 0);
  const scale = Math.max(budgetBytes, total);
  const percent = (bytes: number) => (scale > 0 ? Math.min(100, (bytes / scale) * 100) : 0);

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-baseline justify-between gap-4">
        <span className="font-semibold">{title}</span>
        <span className="text-xs text-muted">
          <span className="tabular-nums text-text">{used}</span> {caption}
        </span>
      </div>
      <div aria-hidden="true" className="relative h-3">
        <div className="flex h-full overflow-hidden rounded-full bg-track">
          {segments.map(({ id, bytes, className }) => (
            <div key={id} className={className} style={{ width: `${percent(bytes)}%` }} />
          ))}
        </div>
        {remainder.over && <Marker className="bg-danger" left={percent(budgetBytes)} />}
        {marker && <Marker className="bg-tight" left={percent(marker.bytes)} />}
      </div>
      <ul className="flex flex-wrap gap-x-4.5 gap-y-1 text-xs text-text-soft">
        {segments.map(({ id, label, className }) => (
          <li key={id} className="flex items-center gap-1.5">
            <span aria-hidden="true" className={`size-2 rounded-xs ${className}`} />
            {label}
          </li>
        ))}
        <li className={`flex items-center gap-1.5 ${remainder.over ? "text-danger" : ""}`}>
          <span
            aria-hidden="true"
            className={remainder.over ? "h-2.5 w-0.5 bg-danger" : "size-2 rounded-xs bg-track ring-1 ring-border-strong"}
          />
          {remainder.label}
        </li>
        {marker && (
          <li className="flex items-center gap-1.5 text-tight">
            <span aria-hidden="true" className="h-2.5 w-0.5 bg-tight" />
            {marker.label}
          </li>
        )}
      </ul>
    </div>
  );
}

function Marker({ left, className }: { left: number; className: string }) {
  return (
    <div
      className={`absolute -top-[5px] h-[22px] w-0.5 -translate-x-1/2 rounded-full ${className}`}
      style={{ left: `${left}%` }}
    />
  );
}
