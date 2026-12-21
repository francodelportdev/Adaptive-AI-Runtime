const UNITS = ["B", "KB", "MB", "GB", "TB"] as const;

// Uses 1024-based units, as operating systems usually report memory
export function formatBytes(bytes: number, locale: string): string {
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < UNITS.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  const maximumFractionDigits = unitIndex >= 3 ? 1 : 0;
  const formatted = new Intl.NumberFormat(locale, { maximumFractionDigits }).format(value);
  return `${formatted} ${UNITS[unitIndex]}`;
}

export function formatPercent(part: number, total: number, locale: string): string {
  const ratio = total > 0 ? part / total : 0;
  return new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 0 }).format(ratio);
}

const PARAMETER_UNITS = [
  { value: 1e12, suffix: "T" },
  { value: 1e9, suffix: "B" },
  { value: 1e6, suffix: "M" },
  { value: 1e3, suffix: "K" },
] as const;

// Model sizes use decimal units, e.g. 7_241_732_096 -> "7.2B"
export function formatParameterCount(count: number, locale: string): string {
  const unit = PARAMETER_UNITS.find((u) => count >= u.value);
  if (!unit) return new Intl.NumberFormat(locale).format(count);
  const value = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(count / unit.value);
  return `${value}${unit.suffix}`;
}

// Context sizes are powers of two, e.g. 8_192 -> "8K"
export function formatTokensShort(tokens: number, locale: string): string {
  const format = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 });
  if (tokens >= 1024 * 1024) return `${format.format(tokens / (1024 * 1024))}M`;
  if (tokens >= 1024) return `${format.format(tokens / 1024)}K`;
  return format.format(tokens);
}

// Tokens per second. The usability level in Rust is picked from the same rounding
export function formatSpeed(value: number, locale: string): string {
  const digits = value < 1 ? { minimumFractionDigits: 2, maximumFractionDigits: 2 } : { maximumFractionDigits: 1 };
  return new Intl.NumberFormat(locale, digits).format(value);
}

// Rounded to whole seconds or minutes, e.g. 330 -> "6 min"
export function formatDuration(seconds: number, locale: string): string {
  const inMinutes = seconds >= 60;
  return new Intl.NumberFormat(locale, {
    style: "unit",
    unit: inMinutes ? "minute" : "second",
    unitDisplay: "short",
    maximumFractionDigits: 0,
  }).format(inMinutes ? seconds / 60 : seconds);
}
