import { Box, Cpu, LayoutDashboard, type LucideIcon, MessageSquare, Settings } from "lucide-react";
import type { PageId } from "../pages/types";

const PAGE_ICONS: Record<PageId, LucideIcon> = {
  dashboard: LayoutDashboard,
  models: Box,
  hardware: Cpu,
  chat: MessageSquare,
  settings: Settings,
};

export function PageIcon({ page }: { page: PageId }) {
  const Icon = PAGE_ICONS[page];
  return <Icon aria-hidden="true" className="size-4 shrink-0" />;
}

// Bars of the mark in docs/brand/app-icon.svg (512 units): width and color, top to bottom
const MARK_BARS = [
  { width: 160, fill: "#5EE6A8" },
  { width: 240, fill: "#6AA8FF" },
  { width: 320, fill: "#7E8896" },
] as const;

// The app's mark, snapped to whole pixels for `size` so the bars stay sharp at 20-28 px. The
// source's thin border is left out: here it would be a blurry fraction of a pixel
export function LogoIcon({ size = 20 }: { size?: number }) {
  const scale = size / 512;
  const height = Math.max(2, Math.round(68 * scale));
  const gap = Math.max(1, Math.round(22 * scale));
  const top = Math.round((size - (3 * height + 2 * gap)) / 2);
  const radius = Math.max(1, Math.round(22 * scale * 10) / 10);
  return (
    <svg
      aria-hidden="true"
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      shapeRendering="crispEdges"
      className="shrink-0"
    >
      <rect width={size} height={size} rx={112 * scale} fill="#0E1115" shapeRendering="geometricPrecision" />
      {MARK_BARS.map(({ width, fill }, index) => {
        const margin = Math.round((size - width * scale) / 2);
        return (
          <rect
            key={fill}
            x={margin}
            y={top + index * (height + gap)}
            width={size - 2 * margin}
            height={height}
            rx={radius}
            fill={fill}
          />
        );
      })}
    </svg>
  );
}
