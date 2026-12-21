import { Box, ChartNoAxesColumn, Cpu, LayoutDashboard, type LucideIcon, MessageSquare, Settings } from "lucide-react";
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

export function LogoIcon() {
  return (
    <span className="flex size-5 shrink-0 items-center justify-center rounded-md border border-accent text-accent">
      <ChartNoAxesColumn aria-hidden="true" className="size-3.5" strokeWidth={2.5} />
    </span>
  );
}
