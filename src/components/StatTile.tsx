import type { ReactNode } from "react";

interface StatTileProps {
  label: string;
  value: ReactNode;
  // Muted text after the value, e.g. a unit or a total
  suffix?: string;
}

export function StatTile({ label, value, suffix }: StatTileProps) {
  return (
    <div className="flex min-w-0 flex-col gap-1 rounded-tile bg-panel-2 px-3.5 py-3">
      <dt className="text-label text-muted">{label}</dt>
      <dd className={"text-lg leading-6 font-semibold break-words tabular-nums"}>
        {value}
        {suffix && <span className="text-xs font-normal whitespace-nowrap text-muted">{suffix}</span>}
      </dd>
    </div>
  );
}
