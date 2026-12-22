interface UsageBarProps {
  used: number;
  total: number;
  label: string;
  className?: string;
  // Use "progressbar" for a running task
  role?: "meter" | "progressbar";
}

export function UsageBar({ used, total, label, className = "bg-weights", role = "meter" }: UsageBarProps) {
  const percent = total > 0 ? Math.min(100, Math.max(0, (used / total) * 100)) : 0;

  return (
    <div
      role={role}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(percent)}
      className="h-2.5 shrink-0 overflow-hidden rounded-full bg-track"
    >
      <div className={`h-full ${className}`} style={{ width: `${percent}%` }} />
    </div>
  );
}
